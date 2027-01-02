//! Admin-only "Move from herdr" card: one-click Start link, linked account name,
//! per-space export-file counts, Import notes tick box, and Start/Pause/Resume import progress
//! (Stage 1 P6).

use std::collections::BTreeMap;
use std::time::Duration;

use gloo_net::http::Request;
use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::agents_pages::{is_talk, AgentLinkInfo, AgentOverviewInfo};
use crate::api;
use crate::frame::Navigate;

const IMPORT_POLL_MS: Duration = Duration::from_secs(2);

#[derive(Deserialize, Clone, PartialEq, Default)]
pub struct SpaceExportPreview {
    pub space_id: String,
    pub name: String,
    pub status: String,
    #[serde(default)]
    pub chats: u64,
    #[serde(default)]
    pub turns: u64,
    #[serde(default)]
    pub notes: u64,
}

#[derive(Deserialize, Clone, PartialEq, Default)]
pub struct ImportCountsView {
    #[serde(default)]
    pub spaces_seen: u64,
    #[serde(default)]
    pub chats_queued: u64,
    #[serde(default)]
    pub export_chats: u64,
    #[serde(default)]
    pub export_turns_imported: u64,
    #[serde(default)]
    pub export_turns_existing: u64,
    #[serde(default)]
    pub notes_imported: u64,
    #[serde(default)]
    pub notes_skipped_existing: u64,
    #[serde(default)]
    pub notes_failed: u64,
    #[serde(default)]
    pub skipped_unknown_type: u64,
    #[serde(default)]
    pub skipped_invalid_record: u64,
    #[serde(default)]
    pub skipped_duplicate_id: u64,
    #[serde(default)]
    pub skipped_oversize_record: u64,
    #[serde(default)]
    pub export_errors: u64,
    #[serde(default)]
    pub spaces: BTreeMap<String, Value>,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct ImportRunView {
    pub id: String,
    pub state: String,
    pub import_notes: bool,
    #[serde(default)]
    pub counts: ImportCountsView,
}

#[derive(Deserialize, Clone, PartialEq, Default)]
pub struct ImportStatusView {
    #[serde(default)]
    pub run: Option<ImportRunView>,
}

#[derive(Deserialize, Clone, PartialEq, Default)]
pub struct ImportExportsView {
    #[serde(default)]
    pub exports: Vec<SpaceExportPreview>,
}

async fn post_empty(path: &str) -> Result<Value, String> {
    let response = Request::post(path)
        .header("content-type", "application/json")
        .body("{}")
        .map_err(crate::api::unreachable)?
        .send()
        .await
        .map_err(|_| "Could not reach Moss. Try again.".to_string())?;
    let ok = response.ok();
    let body = response.json::<Value>().await.unwrap_or(Value::Null);
    if !ok {
        return Err(body["error"]
            .as_str()
            .unwrap_or("Request failed.")
            .to_string());
    }
    Ok(body)
}

async fn post_json(path: &str, payload: &Value) -> Result<Value, String> {
    let response = Request::post(path)
        .json(payload)
        .map_err(crate::api::unreachable)?
        .send()
        .await
        .map_err(|_| "Could not reach Moss. Try again.".to_string())?;
    let ok = response.ok();
    let body = response.json::<Value>().await.unwrap_or(Value::Null);
    if !ok {
        return Err(body["error"]
            .as_str()
            .unwrap_or("Request failed.")
            .to_string());
    }
    Ok(body)
}

pub fn export_preview_summary(item: &SpaceExportPreview) -> String {
    match item.status.as_str() {
        "found" => format!(
            "{} chats · {} turns · {} notes",
            item.chats, item.turns, item.notes
        ),
        "no export file" => "No export file (imports live chats only)".to_string(),
        "export not readable from here" => "Export not readable from here".to_string(),
        "export invalid" => "Export file could not be read".to_string(),
        other => other.to_string(),
    }
}

fn import_state_label(state: &str) -> &'static str {
    match state {
        "running" => "Running",
        "paused" => "Paused",
        "done" => "Done",
        "failed" => "Failed",
        _ => "Unknown",
    }
}

pub fn import_failure_message(state: &str, error: Option<&str>) -> Option<String> {
    if state != "failed" {
        return None;
    }
    let msg = match error.map(str::trim).filter(|s| !s.is_empty()) {
        Some("enqueue_failed") => "Could not schedule the import. Try again.",
        Some(other) => other,
        None => "The import did not finish. Try starting it again.",
    };
    Some(msg.to_string())
}

#[component]
pub fn MoveFromHerdrCard(
    is_admin: bool,
    link: RwSignal<Option<AgentLinkInfo>>,
    overview: RwSignal<Option<AgentOverviewInfo>>,
    on_refresh: Callback<()>,
) -> impl IntoView {
    // Hard guard: a non-admin never sees the Move from herdr card.
    if !is_admin {
        return ().into_any();
    }

    let status = RwSignal::new(None::<ImportStatusView>);
    let exports_preview = RwSignal::new(Vec::<SpaceExportPreview>::new());
    let import_notes = RwSignal::new(true);
    let busy = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let poll_gen = StoredValue::new(0u64);
    let nav = use_context::<Navigate>();

    on_cleanup(move || {
        let _ = poll_gen.try_update_value(|g| *g = g.wrapping_add(1));
    });

    let load_import = move || {
        spawn_local(async move {
            if let Ok(view) = api::get_json::<ImportStatusView>("/api/agents/import").await {
                let running = view.run.as_ref().is_some_and(|r| r.state == "running");
                status.set(Some(view));
                let next = poll_gen.get_value().wrapping_add(1);
                poll_gen.set_value(next);
                if running {
                    schedule_import_poll(status, poll_gen, next);
                }
            }
        });
    };

    let load_exports_once = move || {
        spawn_local(async move {
            if let Ok(view) = api::get_json::<ImportExportsView>("/api/agents/import/exports").await
            {
                exports_preview.set(view.exports);
            }
        });
    };

    // Only react when linked-owner availability actually transitions, not on every 5s poll.
    let can_read_import =
        Memo::new(move |_| link.get().is_some_and(|l| l.linked && l.is_linked_account));

    Effect::new(move |_| {
        if can_read_import.get() {
            load_import();
            load_exports_once();
        } else {
            status.set(None);
            exports_preview.set(Vec::new());
        }
    });

    let on_start_link = move |_| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        error.set(None);
        spawn_local(async move {
            match post_empty("/api/agents/link").await {
                Ok(_) => {
                    busy.set(false);
                    on_refresh.run(());
                }
                Err(msg) => {
                    busy.set(false);
                    error.set(Some(msg));
                }
            }
        });
    };

    let on_start_import = move |_| {
        if busy.get_untracked() {
            return;
        }
        let notes = import_notes.get_untracked();
        busy.set(true);
        error.set(None);
        spawn_local(async move {
            match post_json("/api/agents/import", &json!({ "import_notes": notes })).await {
                Ok(_) => {
                    busy.set(false);
                    load_import();
                }
                Err(msg) => {
                    busy.set(false);
                    error.set(Some(msg));
                }
            }
        });
    };

    let on_pause = move |_| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        error.set(None);
        spawn_local(async move {
            match post_empty("/api/agents/import/pause").await {
                Ok(_) => {
                    busy.set(false);
                    load_import();
                }
                Err(msg) => {
                    busy.set(false);
                    error.set(Some(msg));
                }
            }
        });
    };

    let on_resume = move |_| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        error.set(None);
        spawn_local(async move {
            match post_empty("/api/agents/import/resume").await {
                Ok(_) => {
                    busy.set(false);
                    load_import();
                }
                Err(msg) => {
                    busy.set(false);
                    error.set(Some(msg));
                }
            }
        });
    };

    view! {
        <section
            class="agents-move"
            class:jds-setting-section=move || link.get().is_some_and(|l| l.linked)
            data-move-from-herdr="true"
            aria-label="Move from herdr"
        >
            {move || link.get().filter(|l| l.linked).map(|l| {
                let name = l.linked_account_name.unwrap_or_else(|| "Unknown account".into());
                view! {
                    <div class="jds-setting-section__head">
                        <h2 class="jds-setting-section__title">"Move from herdr"</h2>
                        <span class="jds-hint" data-linked-account=name.clone()>
                            {format!("Linked to {name}")}
                        </span>
                    </div>
                }
            })}

            {move || error.get().map(|msg| view! {
                <p class="jds-hint jds-hint--error" role="alert">{msg}</p>
            })}

            {move || {
                let Some(link_view) = link.get() else {
                    return ().into_any();
                };
                let can_write = is_talk(&link_view.level);
                if !link_view.linked {
                    return view! {
                        <div class="jds-empty jds-empty--page">
                            <div class="jds-empty__title">"Bring your agents in"</div>
                            <div class="jds-empty__sub">
                                "Link herdr to see its spaces, tasks and chats here."
                            </div>
                            <div class="jds-empty__actions">
                                {if can_write {
                                    view! {
                                        <button
                                            type="button"
                                            class="jds-btn jds-btn--primary"
                                            data-action="start-link"
                                            disabled=move || busy.get()
                                            on:click=on_start_link
                                        >
                                            {move || if busy.get() { "Linking" } else { "Link herdr" }}
                                        </button>
                                    }.into_any()
                                } else {
                                    view! {
                                        <div class="agents-actions">
                                            <span class="jds-badge jds-badge--neutral" data-agent-look-only="true">"Look only"</span>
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
                                        </div>
                                    }.into_any()
                                }}
                            </div>
                        </div>
                    }.into_any();
                }

                if !link_view.is_linked_account {
                    let who = link_view
                        .linked_account_name
                        .unwrap_or_else(|| "another account".into());
                    return view! {
                        <p class="jds-hint" data-linked-notice="true">
                            {format!("{who} linked herdr, so only that account can import from it.")}
                        </p>
                    }.into_any();
                }

                let ov = overview.get();
                let st = status.get().unwrap_or_default();
                let space_count = ov.as_ref().map(|o| o.spaces.len()).unwrap_or(0);
                let task_count = ov.as_ref().map(|o| o.tasks.len()).unwrap_or(0);
                let chat_count = ov
                    .as_ref()
                    .map(|o| {
                        o.spaces.iter().filter(|s| s.coordinator.is_some()).count()
                            + o.tasks.iter().filter(|t| t.chat.is_some()).count()
                    })
                    .unwrap_or(0);
                let run = st.run.clone();
                let run_state = run.as_ref().map(|r| r.state.clone()).unwrap_or_default();
                let is_running = run_state == "running";
                let exports = exports_preview.get();

                view! {
                    <div class="agents-move__body">
                        <p class="agents-move-found">
                            {format!(
                                "Found {space_count} {}, {task_count} {}, {chat_count} {}.",
                                if space_count == 1 { "space" } else { "spaces" },
                                if task_count == 1 { "task" } else { "tasks" },
                                if chat_count == 1 { "chat" } else { "chats" },
                            )}
                        </p>

                        {(!exports.is_empty()).then(|| view! {
                            <ul class="jds-rows" data-export-previews="true" aria-label="Export files">
                                {exports.into_iter().map(|ex| {
                                    let summary = export_preview_summary(&ex);
                                    view! {
                                        <li data-export-space=ex.space_id.clone()>
                                            <span class="jds-rows__main">
                                                <span class="jds-rows__title">{ex.name}</span>
                                            </span>
                                            <span class="jds-rows__detail">{summary}</span>
                                        </li>
                                    }
                                }).collect_view()}
                            </ul>
                        })}

                        {can_write.then(|| view! {
                            <div class="agents-move-controls">
                                <label class="agents-move-check">
                                    <input
                                        type="checkbox"
                                        data-input="import-notes"
                                        prop:checked=move || import_notes.get()
                                        disabled=move || busy.get() || is_running
                                        on:change=move |ev: ev::Event| {
                                            import_notes.set(event_target_checked(&ev));
                                        }
                                    />
                                    <span>"Also import notes"</span>
                                </label>

                                <div class="agents-actions">
                                    {match run_state.as_str() {
                                        "running" => view! {
                                            <button
                                                type="button"
                                                class="jds-btn jds-btn--secondary"
                                                data-action="pause-import"
                                                disabled=move || busy.get()
                                                on:click=on_pause
                                            >
                                                "Pause"
                                            </button>
                                        }.into_any(),
                                        "paused" => view! {
                                            <button
                                                type="button"
                                                class="jds-btn jds-btn--primary"
                                                data-action="resume-import"
                                                disabled=move || busy.get()
                                                on:click=on_resume
                                            >
                                                "Resume"
                                            </button>
                                        }.into_any(),
                                        _ => view! {
                                            <button
                                                type="button"
                                                class="jds-btn jds-btn--primary"
                                                data-action="start-import"
                                                disabled=move || busy.get()
                                                on:click=on_start_import
                                            >
                                                {move || if busy.get() { "Starting" } else { "Start import" }}
                                            </button>
                                        }.into_any(),
                                    }}
                                </div>
                            </div>
                        })}

                        {run.map(|r| {
                            let c = r.counts;
                            let state_label = import_state_label(&r.state);
                            let failure_reason = import_failure_message(&r.state, c.error.as_deref());
                            let skipped_total = c.skipped_unknown_type
                                + c.skipped_invalid_record
                                + c.skipped_duplicate_id
                                + c.skipped_oversize_record;
                            view! {
                                <div class="agents-import-progress" data-import-state=r.state.clone()>
                                    <div class="agents-import-progress__head">
                                        <span class="jds-label">"Import progress"</span>
                                        <span class="jds-badge jds-badge--pill">{state_label}</span>
                                    </div>
                                    {failure_reason.map(|msg| view! {
                                        <p class="jds-hint jds-hint--error" role="alert" data-import-error="true">
                                            {msg}
                                        </p>
                                    })}
                                    <dl class="agents-import-counts">
                                        <div class="agents-import-count">
                                            <dt>"Spaces"</dt>
                                            <dd>{c.spaces_seen}</dd>
                                        </div>
                                        <div class="agents-import-count">
                                            <dt>"Live chats queued"</dt>
                                            <dd>{c.chats_queued}</dd>
                                        </div>
                                        <div class="agents-import-count">
                                            <dt>"Export chats"</dt>
                                            <dd>{c.export_chats}</dd>
                                        </div>
                                        <div class="agents-import-count">
                                            <dt>"Export turns"</dt>
                                            <dd>{format!("{} imported ({} kept)", c.export_turns_imported, c.export_turns_existing)}</dd>
                                        </div>
                                        <div class="agents-import-count">
                                            <dt>"Notes"</dt>
                                            <dd>{format!("{} imported ({} existing kept)", c.notes_imported, c.notes_skipped_existing)}</dd>
                                        </div>
                                        {(skipped_total > 0).then(|| view! {
                                            <div class="agents-import-count">
                                                <dt>"Skipped records"</dt>
                                                <dd>{skipped_total}</dd>
                                            </div>
                                        })}
                                    </dl>
                                </div>
                            }
                        })}
                    </div>
                }.into_any()
            }}
        </section>
    }.into_any()
}

fn schedule_import_poll(
    status: RwSignal<Option<ImportStatusView>>,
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
                if let Ok(view) = api::get_json::<ImportStatusView>("/api/agents/import").await {
                    let still_running = view.run.as_ref().is_some_and(|r| r.state == "running");
                    status.set(Some(view));
                    if still_running && poll_gen.try_get_value() == Some(generation) {
                        schedule_import_poll(status, poll_gen, generation);
                    }
                }
            });
        },
        IMPORT_POLL_MS,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_export_preview_statuses_plainly() {
        let found = SpaceExportPreview {
            space_id: "s1".into(),
            name: "Alpha".into(),
            status: "found".into(),
            chats: 2,
            turns: 10,
            notes: 3,
        };
        assert_eq!(
            export_preview_summary(&found),
            "2 chats · 10 turns · 3 notes"
        );

        let missing = SpaceExportPreview {
            status: "no export file".into(),
            ..found.clone()
        };
        assert_eq!(
            export_preview_summary(&missing),
            "No export file (imports live chats only)"
        );

        let remote = SpaceExportPreview {
            status: "export not readable from here".into(),
            ..found
        };
        assert_eq!(
            export_preview_summary(&remote),
            "Export not readable from here"
        );
    }

    #[test]
    fn failed_import_surfaces_error_reason_or_plain_fallback() {
        let parsed: ImportCountsView = serde_json::from_value(json!({
            "spaces_seen": 1,
            "error": "herdr is not reachable right now."
        }))
        .unwrap();
        assert_eq!(
            import_failure_message("failed", parsed.error.as_deref()),
            Some("herdr is not reachable right now.".to_string())
        );
        assert_eq!(
            import_failure_message("failed", Some("enqueue_failed")),
            Some("Could not schedule the import. Try again.".to_string())
        );
        assert_eq!(
            import_failure_message("failed", None),
            Some("The import did not finish. Try starting it again.".to_string())
        );
        assert_eq!(import_failure_message("running", None), None);
    }
}
