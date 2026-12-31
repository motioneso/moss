//! New task modal dialog on `/agents/space/<id>` (Daily work Phase 3).
//! Adds a `To do` task via `POST /api/agents/spaces/{id}/tasks` without starting an agent.
//! Optional **Ask to start** sends one deterministic sentence to the space's coordinator.

use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_module_ui::{Button, ButtonVariant, Dialog, Field, FormLabel, IconButton};

use crate::agents_pages::{
    ask_to_start_sentence, create_space_task, send_coordinator_message, MAX_TASK_TEXT_CHARS,
    MAX_TASK_TITLE_CHARS,
};
use crate::frame::Icon;
use crate::icons;

pub fn validate_new_task_inputs(title: &str, brief: &str) -> Result<(String, String), String> {
    let clean_title = title.trim();
    if clean_title.is_empty() {
        return Err("Enter a task title.".to_string());
    }
    if clean_title.chars().count() > MAX_TASK_TITLE_CHARS {
        return Err(format!(
            "Title must be {MAX_TASK_TITLE_CHARS} characters or fewer."
        ));
    }
    let clean_brief = brief.trim();
    if clean_brief.chars().count() > MAX_TASK_TEXT_CHARS {
        return Err(format!(
            "Brief must be {MAX_TASK_TEXT_CHARS} characters or fewer."
        ));
    }
    Ok((clean_title.to_owned(), clean_brief.to_owned()))
}

#[component]
pub fn NewTaskDialog(
    space_id: String,
    space_name: String,
    coordinator_key: Option<String>,
    on_close: Callback<()>,
    on_created: Callback<String>,
    on_refresh: Callback<()>,
) -> impl IntoView {
    let title = RwSignal::new(String::new());
    let brief = RwSignal::new(String::new());
    let submitting = RwSignal::new(false);
    // Spec §5.1: Moss never repeats a write after `Uncertain`.
    let uncertain_locked = RwSignal::new(false);
    // Holds the created task ref if task creation succeeded and only the follow-up coordinator
    // message failed, so retrying "Ask to start" never creates a duplicate task.
    let created_pending_start = RwSignal::new(None::<String>);
    let error = RwSignal::new(None::<String>);

    let sid = StoredValue::new(space_id);
    let coord = StoredValue::new(coordinator_key);
    let has_coordinator = coord.get_value().is_some();

    let run_submit = move |ask_to_start: bool| {
        if submitting.get_untracked() || uncertain_locked.get_untracked() {
            return;
        }
        error.set(None);

        // If the task was already created and only the coordinator message needs a retry:
        if let Some(existing_ref) = created_pending_start.get_untracked() {
            let Some(ckey) = coord.get_value() else {
                on_created.run(existing_ref);
                return;
            };
            submitting.set(true);
            spawn_local(async move {
                let sentence = ask_to_start_sentence(&existing_ref);
                match send_coordinator_message(&ckey, &sentence).await {
                    Ok(()) => on_created.run(existing_ref),
                    Err(err) => {
                        if err.uncertain {
                            let _ = uncertain_locked.try_set(true);
                            on_refresh.run(());
                        }
                        let _ = error.try_set(Some(format!(
                            "Task {existing_ref} is in To do, but the coordinator message failed: {}",
                            err.message
                        )));
                    }
                }
                let _ = submitting.try_set(false);
            });
            return;
        }

        let (clean_title, clean_brief) =
            match validate_new_task_inputs(&title.get_untracked(), &brief.get_untracked()) {
                Ok(pair) => pair,
                Err(msg) => {
                    error.set(Some(msg));
                    return;
                }
            };

        let target_space = sid.get_value();
        let coord_key = if ask_to_start {
            coord.get_value()
        } else {
            None
        };
        submitting.set(true);
        spawn_local(async move {
            match create_space_task(&target_space, &clean_title, &clean_brief).await {
                Ok(created_ref) => {
                    if let Some(ckey) = coord_key {
                        let sentence = ask_to_start_sentence(&created_ref);
                        match send_coordinator_message(&ckey, &sentence).await {
                            Ok(()) => on_created.run(created_ref),
                            Err(err) => {
                                on_refresh.run(());
                                if err.uncertain {
                                    let _ = uncertain_locked.try_set(true);
                                }
                                let _ = created_pending_start.try_set(Some(created_ref.clone()));
                                let _ = error.try_set(Some(format!(
                                    "Task {created_ref} was added to To do, but asking the coordinator failed: {}",
                                    err.message
                                )));
                            }
                        }
                    } else {
                        on_created.run(created_ref);
                    }
                }
                Err(err) => {
                    if err.uncertain {
                        let _ = uncertain_locked.try_set(true);
                        on_refresh.run(());
                    }
                    let _ = error.try_set(Some(err.message));
                }
            }
            let _ = submitting.try_set(false);
        });
    };

    view! {
        <Dialog
            title=format!("New task in {space_name}")
            on_close=Callback::new(move |_| on_close.run(()))
        >
            <div class="jds-dialog__head" data-new-task-dialog="true">
                <div class="jds-dialog__heading">
                    <h2 class="jds-dialog__title">"New task"</h2>
                    <IconButton
                        aria_label="Close new task"
                        disabled=Signal::derive(move || submitting.get())
                        on_click=Callback::new(move |_| on_close.run(()))
                    >
                        <Icon svg=icons::X name="x" size=18 />
                    </IconButton>
                </div>
                <p class="jds-dialog__desc">
                    "New tasks wait in To do until the coordinator starts them."
                </p>
            </div>

            <div class="jds-dialog__body">
                <form
                    id="agents-new-task-form"
                    class="jds-form"
                    on:submit=move |ev: ev::SubmitEvent| {
                        ev.prevent_default();
                        run_submit(false);
                    }
                >
                    <Field>
                        <FormLabel control_id="agents-new-task-title">"Title"</FormLabel>
                        <input
                            id="agents-new-task-title"
                            class="jds-input"
                            type="text"
                            maxlength="300"
                            autocomplete="off"
                            placeholder="What needs doing"
                            data-input="new-task-title"
                            disabled=move || submitting.get() || created_pending_start.get().is_some()
                            prop:value=move || title.get()
                            on:input=move |ev| {
                                uncertain_locked.set(false);
                                title.set(event_target_value(&ev));
                            }
                        />
                    </Field>
                    <Field>
                        <FormLabel control_id="agents-new-task-brief">"Brief"</FormLabel>
                        <textarea
                            id="agents-new-task-brief"
                            class="jds-textarea"
                            rows="5"
                            maxlength="4000"
                            placeholder="Goal, scope, and checks (optional)"
                            data-input="new-task-brief"
                            disabled=move || submitting.get() || created_pending_start.get().is_some()
                            prop:value=move || brief.get()
                            on:input=move |ev| {
                                uncertain_locked.set(false);
                                brief.set(event_target_value(&ev));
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
                {has_coordinator.then(|| view! {
                    <button
                        type="button"
                        class="jds-btn jds-btn--secondary"
                        data-action="ask-to-start-new-task"
                        disabled=move || {
                            submitting.get()
                                || uncertain_locked.get()
                                || (created_pending_start.get().is_none()
                                    && title.get().trim().is_empty())
                        }
                        on:click=move |_| run_submit(true)
                    >
                        "Ask to start"
                    </button>
                })}
                {move || created_pending_start.get().is_none().then(|| view! {
                    <button
                        type="submit"
                        form="agents-new-task-form"
                        class="jds-btn jds-btn--primary"
                        data-action="submit-new-task"
                        disabled=move || {
                            submitting.get()
                                || uncertain_locked.get()
                                || title.get().trim().is_empty()
                        }
                    >
                        "Add task"
                    </button>
                })}
            </div>
        </Dialog>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_new_task_title_and_brief_bounds() {
        assert!(validate_new_task_inputs("   ", "brief").is_err());
        assert!(validate_new_task_inputs(&"a".repeat(301), "").is_err());
        assert!(validate_new_task_inputs("Valid", &"b".repeat(4001)).is_err());
        let (t, b) = validate_new_task_inputs("  Ship phase 3  ", "  Clean split  ").unwrap();
        assert_eq!(t, "Ship phase 3");
        assert_eq!(b, "Clean split");
    }
}
