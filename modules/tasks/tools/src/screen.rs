//! Public screen markup, rendered with the shared Leptos kit. Account data is
//! loaded only after the opaque frame establishes its parent bridge.
use leptos::prelude::*;
use moss_module_ui::{
    Button, ButtonSize, ButtonType, ButtonVariant, EmptyState, Field, FormLabel, Masthead,
};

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
                        <span id="task-settings-limit" class="jds-setting__detail">"Actions from chat still ask for approval."</span>
                    </span>
                    <span class="jds-setting__control jds-switch">
                        <input id="assistant-auto-execute" type="checkbox" role="switch" disabled aria-describedby="task-settings-limit"/>
                        <span class="jds-switch__track"><span class="jds-switch__thumb"></span></span>
                    </span>
                </label>
                <p id="task-settings-loading" class="jds-hint" role="status">"Loading…"</p>
                <p id="task-settings-saving" class="jds-hint" hidden role="status">"Saving…"</p>
                <p id="task-settings-saved" class="jds-hint" hidden role="status">"Saved."</p>
                <p id="task-settings-save-error" class="jds-hint jds-hint--error" hidden role="alert">"Could not save. Your last saved choice is shown. Try again."</p>
                <div id="task-settings-load-error" class="tasks-notice" hidden role="alert">
                    <p id="task-settings-load-message" class="jds-hint jds-hint--error"></p>
                    <span id="retry-task-settings"><Button variant=ButtonVariant::Secondary size=ButtonSize::Small>"Try again"</Button></span>
                </div>
            </section>
        </main>
    }
    .to_html();
    document("Task settings", "settings-page.mjs", &html)
}

pub fn render() -> String {
    let html = view! {
        <Masthead title="Tasks" field=true compact=true lede="">
            <span id="overview-actions" class="tasks-band-actions" hidden>
                {choice("view", "Layout", "jds-segmented jds-segmented--field", "priority",
                    &[("priority", "List"), ("matrix", "Grid")])}
                <span data-action="new"><Button variant=ButtonVariant::Field>"New task"</Button></span>
            </span>
        </Masthead>
        <main id="tasks-app" class="jds-page tasks-package">
            <p id="notice" class="jds-hint" role="status" aria-live="polite">"Loading your tasks…"</p>
            <div id="page-error" hidden role="alert">
                <EmptyState title="Tasks could not load" description="Check your connection and try again."/>
                {action("reload", "Try again")}
            </div>
                <div id="discard-draft" hidden role="alert">
                    <p>"You have unsaved changes. Keep editing or discard them?"</p>
                    <span id="keep-editing">{action("keep-editing", "Keep editing")}</span>
                    {action("discard-changes", "Discard changes")}
                </div>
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
                        <EmptyState title="No tasks here">{action("clear-filters", "Clear filters")}</EmptyState>
                    </div>
                    <div id="task-results" aria-live="polite"></div>
                    <p id="tracking-note" class="tk-foot" hidden></p>
                </div>
            </section>
            <section id="editor" hidden aria-labelledby="editor-heading">
                <h2 id="editor-heading">"Task details"</h2>
                <form id="task-form" class="tasks-fields">
                    <Field><FormLabel control_id="title">"Title"</FormLabel>
                        <input id="title" name="title" class="jds-input" maxlength="500" required/>
                    </Field>
                    <Field><FormLabel control_id="description">"Description"</FormLabel>
                        <textarea id="description" name="description" class="jds-input" rows="4"></textarea>
                    </Field>
                    <Field><FormLabel control_id="task-assignee">"Assigned to"</FormLabel>
                        <output id="task-assignee" class="jds-caption">"You"</output>
                    </Field>
                    <div class="tasks-columns">
                        <Field><FormLabel control_id="task-list">"List"</FormLabel><select id="task-list" name="listId" class="jds-input" required></select></Field>
                        <Field><FormLabel control_id="task-status">"Status"</FormLabel>
                            <select id="task-status" name="status" class="jds-input">
                                <option value="todo">"To do"</option>
                                <option value="done">"Done"</option><option value="suggested" disabled>"Suggested"</option><option value="archived">"Archived"</option>
                            </select>
                        </Field>
                        <Field><FormLabel control_id="priority">"Priority"</FormLabel>
                            <select id="priority" name="priority" class="jds-input"><option value="">"None"</option>
                                <option value="1">"Someday"</option><option value="2">"Low"</option><option value="3">"Medium"</option><option value="4">"High"</option><option value="5">"Critical"</option>
                            </select>
                        </Field>
                        <Field><FormLabel control_id="effort">"Effort"</FormLabel>
                            <select id="effort" name="effort" class="jds-input"><option value="">"None"</option><option value="quick">"Small"</option><option value="medium">"Medium"</option><option value="large">"Large"</option></select>
                        </Field>
                    </div>
                    <p class="jds-caption">"Dates use your saved timezone. Unchanged dates keep their saved time."</p>
                    <div class="tasks-columns">
                        <Field><FormLabel control_id="due-at">"Due date"</FormLabel><input id="due-at" name="dueAt" type="date" class="jds-input"/></Field>
                        <Field><FormLabel control_id="do-at">"Do date"</FormLabel><input id="do-at" name="doAt" type="date" class="jds-input"/></Field>
                        <Field><FormLabel control_id="repeat">"Repeat"</FormLabel><select id="repeat" name="repeat" class="jds-input"><option value="never">"Never"</option><option value="daily">"Daily"</option><option value="weekly">"Weekly"</option><option value="monthly">"Monthly"</option></select></Field>
                    </div>
                    <section id="new-task-extras" hidden aria-label="Prepare tags and subtasks">
                        <h3>"Tags"</h3>
                        <div id="new-tags" class="tasks-actions"></div>
                        <div class="tasks-inline">
                            <Field><FormLabel control_id="new-tag-name">"New task tag"</FormLabel>
                                <input id="new-tag-name" class="jds-input" maxlength="100" placeholder="Type a tag and press Enter"/>
                            </Field>
                            <span id="add-new-tag"><Button variant=ButtonVariant::Secondary>"Add tag"</Button></span>
                        </div>
                        <div id="new-tag-suggestions" class="tasks-actions" role="group" aria-label="Suggested list tags"></div>
                        <div id="new-tags-error" hidden role="status">
                            <p>"List tags could not load. You can still type tags, or try again."</p>
                            {action("retry-new-tags", "Retry list tags")}
                        </div>
                        <h3>"Subtasks"</h3>
                        <div id="new-subtasks" class="tasks-fields"></div>
                        <span id="add-new-subtask"><Button variant=ButtonVariant::Secondary>"Add subtask"</Button></span>
                        <p id="capture-progress" hidden role="status">"The task was saved. Retry Save task to finish adding its tags and subtasks. The list, tags and subtasks are kept while you retry."</p>
                    </section>
                    <p id="edit-error" hidden role="alert"></p>
                    <div class="tasks-actions">
                        <Button kind=ButtonType::Submit>"Save task"</Button>
                        {action("close-editor", "Back to tasks")}
                        {action("chat", "Ask Moss about this task")}
                    </div>
                </form>
                <div id="task-extras" hidden class="tasks-fields">
                    <section aria-labelledby="subtasks-heading"><h3 id="subtasks-heading">"Subtasks"</h3>
                        <p id="subtasks-loading" hidden role="status">"Loading subtasks…"</p>
                        <div id="subtasks-error" hidden role="alert">
                            <p>"Could not load subtasks. Previously loaded subtasks may be out of date. Retry before changing them."</p>
                            {action("retry-subtasks", "Retry subtasks")}
                        </div>
                        <p id="subtasks-empty" hidden role="status">"No subtasks yet."</p>
                        <div id="subtasks"></div>
                        <form id="subtask-form" class="tasks-inline">
                            <Field><FormLabel control_id="subtask-title">"New subtask"</FormLabel><input id="subtask-title" class="jds-input" required maxlength="500"/></Field>
                            <Button kind=ButtonType::Submit variant=ButtonVariant::Secondary>"Add subtask"</Button>
                        </form>
                    </section>
                    <section aria-labelledby="tags-heading"><h3 id="tags-heading">"Tags"</h3>
                        <p id="task-tags-loading" hidden role="status">"Loading list tags…"</p>
                        <div id="task-tags-error" hidden role="alert">
                            <p>"Could not load list tags. Assigned tags and previously loaded choices are still shown."</p>
                            {action("retry-task-tags", "Retry list tags")}
                        </div>
                        <p id="task-tags-empty" hidden role="status">"No tags in this list yet."</p>
                        <div id="task-tags" class="tasks-actions"></div>
                        <form id="tag-form" class="tasks-inline">
                            <Field><FormLabel control_id="tag-name">"New tag"</FormLabel><input id="tag-name" class="jds-input" required maxlength="100"/></Field>
                            <Button kind=ButtonType::Submit variant=ButtonVariant::Secondary>"Create and assign tag"</Button>
                        </form>
                    </section>
                    <section aria-labelledby="activity-heading"><h3 id="activity-heading">"Activity"</h3>
                        <p id="activity-loading" hidden role="status">"Loading activity…"</p>
                        <div id="activity-error" hidden role="alert">
                            <p>"Could not load activity. Any previously loaded comments are still shown."</p>
                            {action("retry-activity", "Retry activity")}
                        </div>
                        <div id="activity-empty" hidden><EmptyState title="No activity yet. Log progress as you go."/></div>
                        <ol id="activity"></ol>
                        <form id="activity-form" class="tasks-fields">
                            <Field><FormLabel control_id="comment">"Comment"</FormLabel><textarea id="comment" class="jds-input" required rows="3"></textarea></Field>
                            <div><Button kind=ButtonType::Submit variant=ButtonVariant::Secondary>"Add comment"</Button></div>
                            <p id="comment-error" hidden role="alert">"Could not post your comment. Your text is still here; try again."</p>
                            <p class="jds-caption">"Enter to post · Shift+Enter for a new line"</p>
                        </form>
                    </section>
                </div>
            </section>
            <section id="lists-editor" hidden aria-labelledby="lists-heading"><h2 id="lists-heading">"Your lists"</h2>
                <p class="jds-caption">"Your last list is kept. Move tasks to another list before deleting a list that has tasks. Tags from the deleted list are removed; tasks are kept."</p>
                <section id="delete-list-confirmation" hidden aria-labelledby="delete-list-title">
                    <h3 id="delete-list-title">"Delete list?"</h3>
                    <Field><FormLabel control_id="delete-list-destination">"Move tasks to"</FormLabel>
                        <select id="delete-list-destination" class="jds-input"></select>
                    </Field>
                    <p id="delete-list-error" role="alert" hidden></p>
                    <div class="tasks-actions">
                        {action("confirm-delete-list", "Delete list and keep tasks")}
                        <span id="keep-list">{action("keep-list", "Keep list")}</span>
                    </div>
                </section>
                <div id="list-names" class="tasks-fields"></div>
                <form id="list-form" class="tasks-inline">
                    <Field><FormLabel control_id="list-name">"New list"</FormLabel><input id="list-name" class="jds-input" required maxlength="100"/></Field>
                    <Button kind=ButtonType::Submit>"Create list"</Button>
                </form>
                {action("close-lists", "Back to tasks")}
            </section>
            <section id="tags-editor" hidden aria-labelledby="list-tags-heading">
                <h2 id="list-tags-heading">"List tags"</h2>
                <p>"Tags belong to this list. Open a task to assign or remove its tags."</p>
                <p id="tags-error" hidden role="alert"></p>
                <div id="tags-empty" hidden><EmptyState title="No tags yet" description="Create a tag to organise tasks in this list."/></div>
                <div id="tag-names" class="tasks-fields"></div>
                <form id="manage-tag-form" class="tasks-inline">
                    <Field><FormLabel control_id="manage-tag-name">"New list tag"</FormLabel><input id="manage-tag-name" class="jds-input" required maxlength="100"/></Field>
                    <Button kind=ButtonType::Submit>"Create tag"</Button>
                </form>
                {action("close-tags", "Back to lists")}
            </section>
        </main>
    }
    .to_html();
    document("Tasks", "app.mjs", &html)
}
