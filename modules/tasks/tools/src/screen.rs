//! Public screen markup, rendered with the shared Leptos kit. Account data is
//! loaded only after the opaque frame establishes its parent bridge.
use leptos::prelude::*;
use moss_module_ui::{
    Button, ButtonSize, ButtonType, ButtonVariant, EmptyState, Field, FormLabel, Masthead,
};

/// Head of a page that opens over the task list: back, title, and its actions on the right.
fn page_head(
    back: &'static str,
    back_label: &'static str,
    heading: &'static str,
    title: &'static str,
    end: impl IntoView,
) -> impl IntoView {
    view! {<div class="tasks-pagehead">
        <span data-action=back><button type="button" class="jds-iconbtn" aria-label=back_label title=back_label>{icon(BACK)}</button></span>
        <h2 id=heading class="tk-page-title">{title}</h2>
        <div class="tasks-pagehead__end">{end}</div>
    </div>}
}

fn section_head(id: &'static str, title: &'static str) -> impl IntoView {
    view! {<div class="jds-section-head jds-section-head--rule"><h3 id=id class="jds-section-head__title">{title}</h3></div>}
}

/// One red line with its retry, for a panel that could not be read.
fn failure(id: &'static str, message: &'static str, retry: &'static str) -> impl IntoView {
    view! {<p id=id class="jds-hint jds-hint--error" hidden role="alert">{message}" "
    <span data-action=retry><Button variant=ButtonVariant::Link size=ButtonSize::Small>"Try again"</Button></span></p>}
}

fn select(
    id: &'static str,
    name: &'static str,
    items: &'static [(&'static str, &'static str)],
) -> impl IntoView {
    view! {<span class="jds-selectwrap"><select id=id name=name class="jds-select">
        {items.iter().map(|(value, text)| view! {
            <option value=*value disabled=*value == "suggested">{*text}</option>
        }).collect_view()}
    </select></span>}
}

/// A question that blocks the page until it is answered.
fn confirm(
    id: &'static str,
    title_id: &'static str,
    title: &'static str,
    body: impl IntoView,
    foot: impl IntoView,
) -> impl IntoView {
    view! {<div id=id class="jds-dialog-scrim" hidden>
        <div class="jds-dialog tasks-confirm" role="alertdialog" aria-modal="true" aria-labelledby=title_id>
            <div class="jds-dialog__head"><div class="jds-dialog__heading"><h2 id=title_id class="jds-dialog__title">{title}</h2></div></div>
            <div class="jds-dialog__body">{body}</div>
            <div class="jds-dialog__foot">{foot}</div>
        </div>
    </div>}
}

fn action(id: &'static str, label: &'static str) -> impl IntoView {
    view! {<span data-action=id><Button variant=ButtonVariant::Secondary>{label}</Button></span>}
}

/// Lucide outline icon. The path data is static markup owned by this file.
fn icon(path: &'static str) -> impl IntoView {
    view! {<svg width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor"
    stroke-width="2" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
    <path d=path/></svg>}
}
const PLUS: &str = "M5 12h14M12 5v14";
const SEARCH: &str = "m21 21-4.34-4.34M19 11a8 8 0 1 1-16 0 8 8 0 0 1 16 0Z";
const SPARKLE: &str = "M12 3l1.9 5.8a2 2 0 0 0 1.3 1.3L21 12l-5.8 1.9a2 2 0 0 0-1.3 1.3L12 21l-1.9-5.8a2 2 0 0 0-1.3-1.3L3 12l5.8-1.9a2 2 0 0 0 1.3-1.3Z";
const BACK: &str = "M19 12H5m7 7-7-7 7-7";
const FILTER: &str = "M3 6h18M7 12h10M10 18h4";

/// Static segmented control. `choice.mjs` gives it a value and select-like events.
fn choice(
    id: &'static str,
    label: &'static str,
    class: &'static str,
    selected: &'static str,
    items: &'static [(&'static str, &'static str)],
) -> impl IntoView {
    view! {<div id=id class=class role="group" aria-label=label>
        {items.iter().map(|(value, text)| view! {
            <button type="button" class="jds-segmented__opt" data-value=*value
                aria-pressed=(*value == selected).to_string()>{*text}</button>
        }).collect_view()}
    </div>}
}

fn document(title: &str, script: &str, body: &str) -> String {
    format!("<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>{title} · Moss</title><link rel=\"stylesheet\" href=\"/module-shared/park-press.css\"><link rel=\"stylesheet\" href=\"./tasks.css\"><script type=\"module\" src=\"./{script}\"></script></head><body>{body}</body></html>")
}

/// Settings > Tasks. The settings frame around it shows the page title.
pub fn render_settings() -> String {
    let html = view! {
        <main id="tasks-settings" class="jds-page jds-page--settings">
            <section class="jds-setting-section" aria-labelledby="assistant-actions-heading">
                <h2 id="assistant-actions-heading" class="jds-setting-section__title">"Assistant"</h2>
                <label class="jds-setting">
                    <span class="jds-setting__label">"Create and update tasks without asking"
                        <span id="task-settings-limit" class="jds-setting__detail">"Actions from chat still ask for approval"</span>
                    </span>
                    <span class="jds-setting__control jds-switch">
                        <input id="assistant-auto-execute" type="checkbox" role="switch" disabled aria-describedby="task-settings-limit"/>
                        <span class="jds-switch__track"><span class="jds-switch__thumb"></span></span>
                    </span>
                </label>
                <p id="task-settings-loading" class="jds-hint" role="status">"Loading settings"</p>
                <p id="task-settings-saving" class="jds-hint" hidden role="status">"Saving"</p>
                <p id="task-settings-saved" class="jds-hint" hidden role="status">"Saved."</p>
                <p id="task-settings-save-error" class="jds-hint jds-hint--error" hidden role="alert">"That could not be saved. Try again."</p>
                <div id="task-settings-load-error" class="tasks-notice" hidden role="alert">
                    <p id="task-settings-load-message" class="jds-hint jds-hint--error"></p>
                    <span id="retry-task-settings"><Button variant=ButtonVariant::Link>"Try again"</Button></span>
                </div>
            </section>
        </main>
    }
    .to_html();
    document("Task settings", "settings-page.mjs", &html)
}

pub fn render() -> String {
    let html = view! {
        <main id="tasks-app" class="jds-page tasks-package">
        <Masthead title="Tasks" field=true compact=true lede="">
            <span id="overview-actions" class="tasks-band-actions" hidden>
                {choice("view", "Layout", "jds-segmented jds-segmented--field", "priority",
                    &[("priority", "List"), ("matrix", "Grid")])}
                <span data-action="new"><Button variant=ButtonVariant::Field>"New task"</Button></span>
            </span>
        </Masthead>
            <p id="notice" class="jds-load" role="status" aria-live="polite">"Loading tasks"</p>
            <div id="page-error" hidden role="alert">
                <EmptyState title="Tasks could not be loaded">{action("reload", "Try again")}</EmptyState>
            </div>
            {confirm("discard-draft", "discard-title", "Discard your changes?",
                view! {<p>"What you typed on this page will be lost."</p>},
                view! {
                    <span id="keep-editing" data-action="keep-editing"><Button variant=ButtonVariant::Quiet>"Keep editing"</Button></span>
                    <span data-action="discard-changes"><Button variant=ButtonVariant::Danger>"Discard"</Button></span>
                })}
            <section id="overview" class="tasks-layout" aria-label="Your tasks" hidden>
                <nav class="jds-navindex tasks-index" aria-label="Lists">
                    <p class="jds-navindex__label">"Lists"</p>
                    <ul id="list-index" class="jds-navindex__list"></ul>
                    <div class="jds-navindex__foot">
                        <span data-action="manage-lists"><Button variant=ButtonVariant::Link size=ButtonSize::Small>"Manage lists"</Button></span>
                    </div>
                </nav>
                <div class="tasks-main">
                    <form id="quick-task-form" aria-label="Add a task">
                        <div class="tk-add">
                            <span class="tk-add__plus">{icon(PLUS)}</span>
                            <input id="quick-title" aria-label="Task title" maxlength="500" placeholder="Add a task"/>
                            <div class="tk-add__actions">
                                <span id="quick-details"><Button variant=ButtonVariant::Secondary size=ButtonSize::Small>"Details"</Button></span>
                                <Button kind=ButtonType::Submit size=ButtonSize::Small>"Add task"</Button>
                            </div>
                        </div>
                        <p id="quick-error" class="jds-hint jds-hint--error" hidden role="alert"></p>
                    </form>
                    <div class="jds-toolbar">
                        <div class="tasks-picker">
                            <span class="jds-selectwrap"><select id="list-filter" class="jds-select" aria-label="Show list"><option value="">"All lists"</option></select></span>
                            <span data-action="manage-lists"><Button variant=ButtonVariant::Secondary>"Manage"</Button></span>
                        </div>
                        {choice("status-filter", "Status", "jds-segmented", "todo", &[
                            ("todo", "Open"), ("done", "Done"), ("suggested", "Suggested"),
                            ("archived", "Archived"), ("all", "All"),
                        ])}
                        <div class="jds-toolbar__end">
                            <div class="tk-tagfield tasks-search">
                                <span class="ic">{icon(SEARCH)}</span>
                                <input id="search" type="search" aria-label="Search tasks" maxlength="300" placeholder="Search tasks"/>
                                <span id="interpret-search"><button type="button" class="tk-tagfield__action" aria-label="Turn this search into filters" title="Turn this search into filters">{icon(SPARKLE)}</button></span>
                            </div>
                            <details id="list-options" class="jds-popover">
                                <summary class="tk-listbtn">{icon(FILTER)}"Filter"</summary>
                                <div class="jds-popover__panel">
                                    <Field><FormLabel control_id="focus-filter">"Focus"</FormLabel>
                                        <span class="jds-selectwrap"><select id="focus-filter" class="jds-select">
                                            <option value="">"No focus"</option><option value="priorities">"Do First"</option>
                                            <option value="atrisk">"At risk"</option><option value="donetoday">"Done today"</option>
                                        </select></span>
                                    </Field>
                                    <Field><FormLabel control_id="tag-filter">"Tag"</FormLabel>
                                        <span class="jds-selectwrap"><select id="tag-filter" class="jds-select"><option value="">"Add a tag"</option></select></span>
                                    </Field>
                                    <div role="group" aria-labelledby="list-selection-label">
                                        <p id="list-selection-label" class="jds-label">"Lists"</p>
                                        <div id="list-selection" class="tasks-list-selection"></div>
                                    </div>
                                    {action("clear-filters", "Clear filters")}
                                </div>
                            </details>
                        </div>
                    </div>
                    <div class="jds-chiprow tasks-filters">
                        <div id="active-focus" class="jds-chiprow" role="group" aria-label="Active focus"></div>
                        <div id="active-tags" class="jds-chiprow" role="group" aria-label="Active tag filters"></div>
                        <div id="search-intent" class="jds-chiprow" role="group" aria-label="Search filters"></div>
                    </div>
                    <p id="search-warning" class="jds-hint" role="status" hidden></p>
                    <div id="empty" hidden>
                        <EmptyState page=true title="Nothing on your plate">{action("clear-filters", "Clear filters")}</EmptyState>
                    </div>
                    <div id="task-results" aria-live="polite"></div>
                    <p id="tracking-note" class="tk-foot" hidden></p>
                </div>
            </section>
            <section id="editor" class="tasks-editor" hidden aria-labelledby="editor-heading">
                <form id="task-form" class="tasks-editor__form">
                    {page_head("close-editor", "Back to tasks", "editor-heading", "Task", view! {
                        <span data-action="chat"><Button variant=ButtonVariant::Quiet>"Ask Moss"</Button></span>
                        <Button kind=ButtonType::Submit>"Save task"</Button>
                    })}
                    <div class="tasks-editor__main">
                        <p id="edit-error" class="jds-hint jds-hint--error" hidden role="alert"></p>
                        <Field><FormLabel control_id="title">"Title"</FormLabel>
                            <input id="title" name="title" class="jds-input" maxlength="500" required/>
                        </Field>
                        <Field><FormLabel control_id="description">"Description"</FormLabel>
                            <textarea id="description" name="description" class="jds-textarea" rows="5"></textarea>
                        </Field>
                    </div>
                    <div class="tasks-editor__rail">
                        <Field><FormLabel control_id="task-list">"List"</FormLabel>
                            <span class="jds-selectwrap"><select id="task-list" name="listId" class="jds-select" required></select></span>
                        </Field>
                        <div class="tasks-pair">
                            <Field><FormLabel control_id="task-status">"Status"</FormLabel>
                                {select("task-status", "status", &[("todo", "To do"), ("done", "Done"), ("suggested", "Suggested"), ("archived", "Archived")])}
                            </Field>
                            <Field><FormLabel control_id="priority">"Priority"</FormLabel>
                                {select("priority", "priority", &[("", "None"), ("1", "Someday"), ("2", "Low"), ("3", "Medium"), ("4", "High"), ("5", "Critical")])}
                            </Field>
                            <Field><FormLabel control_id="due-at">"Due date"</FormLabel><input id="due-at" name="dueAt" type="date" class="jds-input"/></Field>
                            <Field><FormLabel control_id="do-at">"Do date"</FormLabel><input id="do-at" name="doAt" type="date" class="jds-input"/></Field>
                            <Field><FormLabel control_id="repeat">"Repeat"</FormLabel>
                                {select("repeat", "repeat", &[("never", "Never"), ("daily", "Daily"), ("weekly", "Weekly"), ("monthly", "Monthly")])}
                            </Field>
                            <Field><FormLabel control_id="effort">"Effort"</FormLabel>
                                {select("effort", "effort", &[("", "None"), ("quick", "Small"), ("medium", "Medium"), ("large", "Large")])}
                            </Field>
                        </div>
                        <Field><FormLabel control_id="task-assignee">"Assigned to"</FormLabel>
                            <output id="task-assignee" class="tk-value">"You"</output>
                        </Field>
                    </div>
                    <div id="new-task-extras" class="tasks-stack" hidden>
                        <section class="tasks-panel" aria-labelledby="new-subtasks-heading">
                            {section_head("new-subtasks-heading", "Subtasks")}
                            <div id="new-subtasks" class="tasks-panel"></div>
                            <div class="tasks-inline">
                                <input id="new-subtask-title" class="jds-input" maxlength="500" aria-label="New subtask" placeholder="New subtask"/>
                                <span id="add-new-subtask"><Button variant=ButtonVariant::Secondary>"Add subtask"</Button></span>
                            </div>
                        </section>
                        <section class="tasks-panel" aria-labelledby="new-tags-heading">
                            {section_head("new-tags-heading", "Tags")}
                            <div id="new-tags" class="jds-chiprow"></div>
                            <div class="tasks-inline">
                                <input id="new-tag-name" class="jds-input" maxlength="100" aria-label="New tag" placeholder="New tag"/>
                                <span id="add-new-tag"><Button variant=ButtonVariant::Secondary>"Add tag"</Button></span>
                            </div>
                            <div id="new-tag-suggestions" class="jds-chiprow" role="group" aria-label="Tags in this list"></div>
                            {failure("new-tags-error", "Tags could not be loaded.", "retry-new-tags")}
                        </section>
                        <p id="capture-progress" class="jds-hint jds-hint--error" hidden role="status">"The task was saved without its tags and subtasks. Save again to add them."</p>
                    </div>
                </form>
                <div id="task-extras" hidden class="tasks-stack">
                    <section class="tasks-panel" aria-labelledby="subtasks-heading">
                        {section_head("subtasks-heading", "Subtasks")}
                        <p id="subtasks-loading" class="jds-hint" hidden role="status">"Loading subtasks"</p>
                        {failure("subtasks-error", "Subtasks could not be loaded.", "retry-subtasks")}
                        <p id="subtasks-empty" class="jds-hint" hidden role="status">"No subtasks yet"</p>
                        <div id="subtasks"></div>
                        <form id="subtask-form" class="tasks-inline">
                            <input id="subtask-title" class="jds-input" required maxlength="500" aria-label="New subtask" placeholder="New subtask"/>
                            <Button kind=ButtonType::Submit variant=ButtonVariant::Secondary>"Add subtask"</Button>
                        </form>
                    </section>
                    <section class="tasks-panel" aria-labelledby="tags-heading">
                        {section_head("tags-heading", "Tags")}
                        <p id="task-tags-loading" class="jds-hint" hidden role="status">"Loading tags"</p>
                        {failure("task-tags-error", "Tags could not be loaded.", "retry-task-tags")}
                        <p id="task-tags-empty" class="jds-hint" hidden role="status">"No tags in this list yet"</p>
                        <div id="task-tags" class="jds-chiprow"></div>
                        <form id="tag-form" class="tasks-inline">
                            <input id="tag-name" class="jds-input" required maxlength="100" aria-label="New tag" placeholder="New tag"/>
                            <Button kind=ButtonType::Submit variant=ButtonVariant::Secondary>"Add tag"</Button>
                        </form>
                    </section>
                    <section class="tasks-panel" aria-labelledby="activity-heading">
                        {section_head("activity-heading", "Activity")}
                        <p id="activity-loading" class="jds-hint" hidden role="status">"Loading activity"</p>
                        {failure("activity-error", "Activity could not be loaded.", "retry-activity")}
                        <p id="activity-empty" class="jds-hint" hidden>"No activity yet"</p>
                        <ul id="activity" class="jds-rows"></ul>
                        <form id="activity-form" class="tasks-panel">
                            <textarea id="comment" class="jds-textarea" required rows="3" aria-label="Comment" placeholder="Add a comment"></textarea>
                            <p id="comment-error" class="jds-hint jds-hint--error" hidden role="alert">"That could not be saved. Try again."</p>
                            <div class="tasks-end"><Button kind=ButtonType::Submit variant=ButtonVariant::Secondary>"Add comment"</Button></div>
                        </form>
                    </section>
                </div>
            </section>
            <section id="lists-editor" class="tasks-names" hidden aria-labelledby="lists-heading">
                {page_head("close-lists", "Back to tasks", "lists-heading", "Lists", ())}
                <ul id="list-names" class="jds-rows"></ul>
                <form id="list-form" class="tasks-inline">
                    <input id="list-name" class="jds-input" required maxlength="100" aria-label="New list" placeholder="New list"/>
                    <Button kind=ButtonType::Submit variant=ButtonVariant::Secondary>"Add list"</Button>
                </form>
            </section>
            {confirm("delete-list-confirmation", "delete-list-title", "Delete list?",
                view! {
                    <p>"The tags in this list are deleted too."</p>
                    <Field><FormLabel control_id="delete-list-destination">"Move its tasks to"</FormLabel>
                        <span class="jds-selectwrap"><select id="delete-list-destination" class="jds-select"></select></span>
                    </Field>
                    <p id="delete-list-error" class="jds-hint jds-hint--error" role="alert" hidden></p>
                },
                view! {
                    <span id="keep-list" data-action="keep-list"><Button variant=ButtonVariant::Quiet>"Cancel"</Button></span>
                    <span data-action="confirm-delete-list"><Button variant=ButtonVariant::Danger>"Delete list"</Button></span>
                })}
            <section id="tags-editor" class="tasks-names" hidden aria-labelledby="list-tags-heading">
                {page_head("close-tags", "Back to lists", "list-tags-heading", "Tags", ())}
                <p id="tags-error" class="jds-hint jds-hint--error" hidden role="alert"></p>
                <p id="tags-empty" class="jds-hint" hidden>"No tags yet"</p>
                <ul id="tag-names" class="jds-rows"></ul>
                <form id="manage-tag-form" class="tasks-inline">
                    <input id="manage-tag-name" class="jds-input" required maxlength="100" aria-label="New tag" placeholder="New tag"/>
                    <Button kind=ButtonType::Submit variant=ButtonVariant::Secondary>"Add tag"</Button>
                </form>
            </section>
            {confirm("delete-tag-confirmation", "delete-tag-title", "Delete tag?",
                view! {<p>"It is removed from every task in this list."</p>},
                view! {
                    <span id="keep-tag"><Button variant=ButtonVariant::Quiet>"Cancel"</Button></span>
                    <span id="confirm-delete-tag"><Button variant=ButtonVariant::Danger>"Delete tag"</Button></span>
                })}
        </main>
    }
    .to_html();
    document("Tasks", "app.mjs", &html)
}
