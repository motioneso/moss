//! The TypeScript action-request-card markup, using the stylesheet already shipped by the shell.
use std::collections::HashSet;

use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_shell_contract::{
    ApprovalItem, ApprovalKind, ApprovalState, ApprovalView, ChatThread, CompletedWrite, Decision,
};

#[component]
pub fn ApprovalCard(
    card: ApprovalView,
    unticked: RwSignal<HashSet<String>>,
    on_thread: Callback<ChatThread>,
) -> impl IntoView {
    let busy = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let root = NodeRef::<leptos::html::Div>::new();
    let outcome = match card.state {
        ApprovalState::Pending => None,
        ApprovalState::Approved | ApprovalState::Used => Some("Approved"),
        ApprovalState::Declined => Some("You declined"),
        ApprovalState::TimedOut => Some("Timed out"),
        ApprovalState::Voided => Some("Approval no longer available. Ask Moss again."),
    };
    if let Some(outcome) = outcome {
        request_animation_frame(move || {
            if let Some(el) = root.get_untracked() {
                let _ = el.focus();
            }
        });
        return view! {
            <div class="action-request-outcome" tabindex="-1" node_ref=root data-action-request-id=card.id>
                <p class="chatd-status" role="status">{format!("{outcome} · {}", card.title)}</p>
            </div>
        }.into_any();
    }
    if !card.items.is_empty() {
        return view! {
            <GroupedApprovalCard
                card=card
                unticked=unticked
                busy=busy
                error=error
                root=root
                on_thread=on_thread
            />
        }
        .into_any();
    }
    let complete =
        !card.target.trim().is_empty() && card.fields.iter().all(|f| !f.label.trim().is_empty());
    let id = StoredValue::new(card.id.clone());
    let resolve_with = move |decision, for_turn: bool| {
        if busy.get_untracked() || (decision == Decision::Approve && !complete) {
            return;
        }
        busy.set(true);
        error.set(None);
        spawn_local(async move {
            match crate::api::decide_approval(&id.get_value(), decision, for_turn).await {
                Ok(t) => on_thread.run(t),
                Err(e) => error.set(Some(e)),
            }
            busy.set(false);
            request_animation_frame(move || {
                if let Some(el) = root.get_untracked() {
                    let _ = el.focus();
                }
            });
        });
    };
    let resolve = move |decision| resolve_with(decision, false);
    let permission = card.kind == ApprovalKind::Permission;
    // Only a plain action card can be approved for the rest of the turn. The server refuses
    // the rest.
    let offer_turn = complete
        && !permission
        && !card.danger
        && !card.batch
        && card.content.is_none();
    view! {
        <div class="action-request-card" role="region" aria-label="Action request"
            aria-busy=move || busy.get().to_string() data-action-request-id=card.id tabindex="-1" node_ref=root>
            <div class="jds-card jds-card--pad-sm" aria-label=card.title.clone()>
                <div class="action-request-stack">
                    <h2 class="action-request-title">{card.title.clone()}</h2>
                    {if complete {
                        view! {
                            <p class=if permission { "action-request-target action-request-summary" } else { "action-request-target" }>{card.target}</p>
                            <div class=if permission { "" } else { "action-request-details" }
                                role="region" aria-label="Complete action details" tabindex="0">
                            <dl class="action-request-fields">
                                {card.fields.into_iter().map(|field| view! {
                                    <div class="action-request-field">
                                        <dt>{field.label.clone()}</dt>
                                        <dd>{
                                            if permission && field.label == "Details" {
                                                view! { <pre class="action-request-arguments">{field.value}</pre> }.into_any()
                                            } else { field.value.into_any() }
                                        }</dd>
                                    </div>
                                }).collect_view()}
                            </dl>
                            {card.content.map(|content| view! {
                                <div class="action-request-preview">
                                    <dl class="action-request-preview__meta">
                                        <div class="action-request-preview__row">
                                            <dt class="action-request-preview__label">"Content"</dt>
                                            <dd class="action-request-preview__value">"Review before approving"</dd>
                                        </div>
                                    </dl>
                                    <p class="action-request-preview__body">{content}</p>
                                </div>
                            })}
                            </div>
                        }.into_any()
                    } else {
                        view! { <p class="jds-hint action-request-notice" role="status">"Details for this request aren’t available. Reject it and ask Moss again."</p> }.into_any()
                    }}
                    <div class="action-request-actions">
                        {complete.then(|| view! {
                            <button type="button" class=if card.danger { "jds-btn jds-btn--danger" } else { "jds-btn jds-btn--primary" }
                                disabled=move || busy.get() on:click=move |_| resolve(Decision::Approve)>{if card.batch { "Approve entire batch" } else { "Approve" }}</button>
                        })}
                        {offer_turn.then(|| view! {
                            <button type="button" class="jds-btn jds-btn--secondary" disabled=move || busy.get()
                                data-approve-for-turn="true"
                                on:click=move |_| resolve_with(Decision::Approve, true)>"Approve all of these this turn"</button>
                        })}
                        <button type="button" class="jds-btn jds-btn--secondary" disabled=move || busy.get()
                            on:click=move |_| resolve(Decision::Reject)>{if card.batch { "Reject entire batch" } else { "Reject" }}</button>
                    </div>
                    <Show when=move || busy.get()><p class="jds-hint" role="status">"Resolving…"</p></Show>
                    {move || error.get().map(|e| view! { <p class="form-error" role="status">{e}</p> })}
                </div>
            </div>
        </div>
    }.into_any()
}

#[component]
fn GroupedApprovalCard(
    card: ApprovalView,
    unticked: RwSignal<HashSet<String>>,
    busy: RwSignal<bool>,
    error: RwSignal<Option<String>>,
    root: NodeRef<leptos::html::Div>,
    on_thread: Callback<ChatThread>,
) -> impl IntoView {
    let complete = !card.target.trim().is_empty()
        && card.items.iter().all(|i| {
            !i.label.trim().is_empty() && i.fields.iter().all(|f| !f.label.trim().is_empty())
        });
    let all_ids: Vec<String> = card.items.iter().map(|i| i.id.clone()).collect();
    let total = all_ids.len();
    let all_ids_stored = StoredValue::new(all_ids);
    let selected_count = Memo::new(move |_| {
        let skipped = unticked.get();
        all_ids_stored.with_value(|ids| ids.iter().filter(|id| !skipped.contains(*id)).count())
    });

    let toggle_all = move |_| {
        if busy.get_untracked() {
            return;
        }
        let all_selected = selected_count.get_untracked() == total;
        unticked.update(|set| {
            all_ids_stored.with_value(|ids| {
                if all_selected {
                    for id in ids {
                        set.insert(id.clone());
                    }
                } else {
                    for id in ids {
                        set.remove(id);
                    }
                }
            });
        });
    };

    let resolve_batch = move |approve_selected: bool| {
        if busy.get_untracked() {
            return;
        }
        if approve_selected && (!complete || selected_count.get_untracked() == 0) {
            return;
        }
        let (approved_ids, declined_ids) = all_ids_stored.with_value(|ids| {
            if !approve_selected {
                (Vec::new(), ids.clone())
            } else {
                let skipped = unticked.get_untracked();
                let mut approved = Vec::with_capacity(ids.len());
                let mut declined = Vec::new();
                for id in ids {
                    if skipped.contains(id) {
                        declined.push(id.clone());
                    } else {
                        approved.push(id.clone());
                    }
                }
                (approved, declined)
            }
        });
        busy.set(true);
        error.set(None);
        spawn_local(async move {
            match crate::api::decide_approval_batch(approved_ids.clone(), declined_ids.clone())
                .await
            {
                Ok(t) => {
                    unticked.update(|set| {
                        for id in approved_ids.iter().chain(declined_ids.iter()) {
                            set.remove(id);
                        }
                    });
                    on_thread.run(t);
                }
                Err(e) => error.set(Some(e)),
            }
            busy.set(false);
            request_animation_frame(move || {
                if let Some(el) = root.get_untracked() {
                    let _ = el.focus();
                }
            });
        });
    };

    let permission = card.kind == ApprovalKind::Permission;
    let items: Vec<ApprovalItem> = card.items;
    let danger = card.danger;
    view! {
        <div class="action-request-card" role="region" aria-label="Action request"
            aria-busy=move || busy.get().to_string() data-action-request-id=card.id data-action-batch="true" tabindex="-1" node_ref=root>
            <div class="jds-card jds-card--pad-sm" aria-label=card.title.clone()>
                <div class="action-request-stack">
                    <h2 class="action-request-title">{card.title.clone()}</h2>
                    {if complete {
                        view! {
                            <p class=if permission { "action-request-target action-request-summary" } else { "action-request-target" }>{card.target}</p>
                            <div class="action-request-batch__bar">
                                <span class="action-request-batch__count">
                                    {move || format!("{} of {} selected", selected_count.get(), total)}
                                </span>
                                <button
                                    type="button"
                                    class="jds-btn jds-btn--quiet jds-btn--sm"
                                    disabled=move || busy.get()
                                    on:click=toggle_all
                                >
                                    {move || if selected_count.get() == total { "Unselect all" } else { "Select all" }}
                                </button>
                            </div>
                            <div class="action-request-details action-request-details--batch"
                                role="region" aria-label="Complete action details" tabindex="0">
                                <ul class="action-request-batch" role="list">
                                    {items.into_iter().map(|item| {
                                        let item_id = item.id.clone();
                                        let id_for_check = item_id.clone();
                                        let id_for_change = item_id.clone();
                                        let has_fields = !item.fields.is_empty();
                                        view! {
                                            <li class="action-request-batch__row" data-batch-item-id=item_id>
                                                <label class="action-request-batch__item">
                                                    <input
                                                        type="checkbox"
                                                        class="action-request-batch__check"
                                                        prop:checked=move || !unticked.with(|s| s.contains(&id_for_check))
                                                        disabled=move || busy.get()
                                                        on:change=move |ev| {
                                                            let checked = event_target_checked(&ev);
                                                            unticked.update(|set| {
                                                                if checked {
                                                                    set.remove(&id_for_change);
                                                                } else {
                                                                    set.insert(id_for_change.clone());
                                                                }
                                                            });
                                                        }
                                                    />
                                                    <span class="action-request-batch__body">
                                                        <span class="action-request-batch__label">{item.label}</span>
                                                        {has_fields.then(|| view! {
                                                            <dl class="action-request-fields action-request-batch__fields">
                                                                {item.fields.into_iter().map(|field| view! {
                                                                    <div class="action-request-field">
                                                                        <dt>{field.label}</dt>
                                                                        <dd>{field.value}</dd>
                                                                    </div>
                                                                }).collect_view()}
                                                            </dl>
                                                        })}
                                                        {item.content.map(|content| view! {
                                                            <div class="action-request-preview">
                                                                <dl class="action-request-preview__meta">
                                                                    <div class="action-request-preview__row">
                                                                        <dt class="action-request-preview__label">"Content"</dt>
                                                                        <dd class="action-request-preview__value">"Review before approving"</dd>
                                                                    </div>
                                                                </dl>
                                                                <p class="action-request-preview__body">{content}</p>
                                                            </div>
                                                        })}
                                                    </span>
                                                </label>
                                            </li>
                                        }
                                    }).collect_view()}
                                </ul>
                            </div>
                        }.into_any()
                    } else {
                        view! { <p class="jds-hint action-request-notice" role="status">"Details for this request aren’t available. Reject it and ask Moss again."</p> }.into_any()
                    }}
                    <div class="action-request-actions">
                        {complete.then(|| view! {
                            <button
                                type="button"
                                class=if danger { "jds-btn jds-btn--danger" } else { "jds-btn jds-btn--primary" }
                                disabled=move || busy.get() || selected_count.get() == 0
                                on:click=move |_| resolve_batch(true)
                            >
                                {move || {
                                    let count = selected_count.get();
                                    if count == total {
                                        "Approve all".to_owned()
                                    } else if count == 0 {
                                        "Approve selected".to_owned()
                                    } else {
                                        format!("Approve {count} of {total}")
                                    }
                                }}
                            </button>
                        })}
                        <button
                            type="button"
                            class="jds-btn jds-btn--secondary"
                            disabled=move || busy.get()
                            on:click=move |_| resolve_batch(false)
                        >
                            "Decline all"
                        </button>
                    </div>
                    <Show when=move || busy.get()><p class="jds-hint" role="status">"Resolving…"</p></Show>
                    {move || error.get().map(|e| view! { <p class="form-error" role="status">{e}</p> })}
                </div>
            </div>
        </div>
    }
}

#[component]
pub fn DoneRow(done: CompletedWrite) -> impl IntoView {
    view! {
        <div class="action-request-outcome chatd-receipt" data-completed-write-id=done.id>
            <p class="chatd-status" role="status">"Done"</p>
            <dl class="action-request-fields">
                {done.changed.into_iter().map(|f| view! {
                    <div class="action-request-field">
                        <dt>{f.label}</dt>
                        <dd>{
                            if f.before.is_empty() {
                                f.after.into_any()
                            } else {
                                view! { <span class="chatd-was">{f.before}</span>" → "{f.after} }.into_any()
                            }
                        }</dd>
                    </div>
                }).collect_view()}
            </dl>
        </div>
    }
}
