//! Send-back controls for Ready tasks (Daily work Phase 3):
//! - `SendBackDialog` opened directly from a Ready board card
//! - `SendBackBox` opened inline inside `TaskDetailDialog`

use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_module_ui::{Button, ButtonVariant, Dialog, Field, FormLabel, IconButton};

use crate::agents_pages::{send_back_task, AgentTaskInfo, MAX_TASK_TEXT_CHARS};
use crate::frame::Icon;
use crate::icons;

pub fn validate_send_back_comment(raw: &str) -> Result<Option<String>, String> {
    let trimmed = raw.trim();
    if trimmed.chars().count() > MAX_TASK_TEXT_CHARS {
        return Err(format!(
            "Comment must be {MAX_TASK_TEXT_CHARS} characters or fewer."
        ));
    }
    if trimmed.is_empty() {
        Ok(None)
    } else {
        Ok(Some(trimmed.to_owned()))
    }
}

#[component]
pub fn SendBackBox(
    task_ref: String,
    on_cancel: Callback<()>,
    on_sent_back: Callback<()>,
    on_refresh: Callback<()>,
) -> impl IntoView {
    let comment = RwSignal::new(String::new());
    let submitting = RwSignal::new(false);
    let uncertain_locked = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let tref = StoredValue::new(task_ref);

    let submit = move || {
        if submitting.get_untracked() || uncertain_locked.get_untracked() {
            return;
        }
        error.set(None);
        let parsed = match validate_send_back_comment(&comment.get_untracked()) {
            Ok(c) => c,
            Err(msg) => {
                error.set(Some(msg));
                return;
            }
        };
        let target_ref = tref.get_value();
        submitting.set(true);
        spawn_local(async move {
            match send_back_task(&target_ref, parsed.as_deref()).await {
                Ok(()) => on_sent_back.run(()),
                Err(err) => {
                    if err.uncertain {
                        uncertain_locked.set(true);
                        on_refresh.run(());
                    }
                    error.set(Some(err.message));
                }
            }
            submitting.set(false);
        });
    };

    view! {
        <div class="jds-inset" data-send-back-box="true">
            <form
                class="jds-form"
                on:submit=move |ev: ev::SubmitEvent| {
                    ev.prevent_default();
                    submit();
                }
            >
                <Field>
                    <FormLabel control_id="agents-detail-send-back-comment">
                        "What needs to change"
                    </FormLabel>
                    <textarea
                        id="agents-detail-send-back-comment"
                        class="jds-textarea"
                        rows="3"
                        maxlength="4000"
                        placeholder="Tell the coordinator what to fix (optional)"
                        data-input="send-back-comment"
                        disabled=move || submitting.get()
                        prop:value=move || comment.get()
                        on:input=move |ev| {
                            uncertain_locked.set(false);
                            comment.set(event_target_value(&ev));
                        }
                    ></textarea>
                </Field>
                {move || error.get().map(|msg| view! {
                    <p class="jds-hint jds-hint--error" role="alert">{msg}</p>
                })}
                <div class="agents-sendback__actions">
                    <button
                        type="submit"
                        class="jds-btn jds-btn--primary jds-btn--sm"
                        data-action="confirm-send-back"
                        disabled=move || submitting.get() || uncertain_locked.get()
                    >
                        "Send back"
                    </button>
                    <button
                        type="button"
                        class="jds-btn jds-btn--quiet jds-btn--sm"
                        data-action="cancel-send-back"
                        disabled=move || submitting.get()
                        on:click=move |_| on_cancel.run(())
                    >
                        "Cancel"
                    </button>
                </div>
            </form>
        </div>
    }
}

#[component]
pub fn SendBackDialog(
    task: AgentTaskInfo,
    on_close: Callback<()>,
    on_sent_back: Callback<()>,
    on_refresh: Callback<()>,
) -> impl IntoView {
    let comment = RwSignal::new(String::new());
    let submitting = RwSignal::new(false);
    let uncertain_locked = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let tref = StoredValue::new(task.reference.clone());

    let submit = move || {
        if submitting.get_untracked() || uncertain_locked.get_untracked() {
            return;
        }
        error.set(None);
        let parsed = match validate_send_back_comment(&comment.get_untracked()) {
            Ok(c) => c,
            Err(msg) => {
                error.set(Some(msg));
                return;
            }
        };
        let target_ref = tref.get_value();
        submitting.set(true);
        spawn_local(async move {
            match send_back_task(&target_ref, parsed.as_deref()).await {
                Ok(()) => on_sent_back.run(()),
                Err(err) => {
                    if err.uncertain {
                        uncertain_locked.set(true);
                        on_refresh.run(());
                    }
                    error.set(Some(err.message));
                }
            }
            submitting.set(false);
        });
    };

    view! {
        <Dialog
            title=format!("Send back {}", task.reference)
            on_close=Callback::new(move |_| {
                if !submitting.get_untracked() {
                    on_close.run(());
                }
            })
        >
            <div class="jds-dialog__head" data-send-back-dialog=task.reference.clone()>
                <div class="jds-dialog__heading">
                    <h2 class="jds-dialog__title">"Send back"</h2>
                    <IconButton
                        aria_label="Close send back"
                        disabled=Signal::derive(move || submitting.get())
                        on_click=Callback::new(move |_| on_close.run(()))
                    >
                        <Icon svg=icons::X name="x" size=18 />
                    </IconButton>
                </div>
                <p class="jds-dialog__desc">
                    {format!("{} · {}", task.reference, task.title)}
                </p>
            </div>

            <div class="jds-dialog__body">
                <form
                    id="agents-send-back-form"
                    class="jds-form"
                    on:submit=move |ev: ev::SubmitEvent| {
                        ev.prevent_default();
                        submit();
                    }
                >
                    <Field>
                        <FormLabel control_id="agents-send-back-comment">
                            "What needs to change"
                        </FormLabel>
                        <textarea
                            id="agents-send-back-comment"
                            class="jds-textarea"
                            rows="4"
                            maxlength="4000"
                            placeholder="Tell the coordinator what to fix (optional)"
                            data-input="send-back-comment"
                            disabled=move || submitting.get()
                            prop:value=move || comment.get()
                            on:input=move |ev| {
                                uncertain_locked.set(false);
                                comment.set(event_target_value(&ev));
                            }
                        ></textarea>
                    </Field>
                    {move || error.get().map(|msg| view! {
                        <p class="jds-hint jds-hint--error" role="alert">{msg}</p>
                    })}
                </form>
            </div>

            <div class="jds-dialog__foot">
                <Button
                    variant=ButtonVariant::Quiet
                    disabled=Signal::derive(move || submitting.get())
                    on_click=Callback::new(move |_| on_close.run(()))
                >
                    "Cancel"
                </Button>
                <button
                    type="submit"
                    form="agents-send-back-form"
                    class="jds-btn jds-btn--primary"
                    data-action="confirm-send-back"
                    disabled=move || submitting.get() || uncertain_locked.get()
                >
                    "Send back"
                </button>
            </div>
        </Dialog>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_send_back_comment_bounds() {
        assert_eq!(validate_send_back_comment("   ").unwrap(), None);
        assert_eq!(
            validate_send_back_comment("  Check time zone  ").unwrap(),
            Some("Check time zone".to_string())
        );
        assert!(validate_send_back_comment(&"x".repeat(4001)).is_err());
    }
}
