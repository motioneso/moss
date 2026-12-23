//! Settings / You: the Assistant and Alerts panes.

use gloo_net::http::Method;
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_module_ui::{
    ActionFailure, ActionState, ActionStore, Button, ButtonType, ButtonVariant, Dialog,
    DisclosureToggle, Segmented, StoredActionStatus, Switch,
};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::pane_head::{LoadFailed, PaneHead, SectionWait};
use crate::you_settings::{busy, send, Row};

const INSTRUCTIONS_DONE: &str = "Instructions saved.";

#[derive(Deserialize, Clone, PartialEq)]
struct Assistant {
    name: String,
    answers: String,
    instructions: String,
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Yolo {
    instance_enabled: bool,
    #[serde(rename = "self")]
    own: YoloOwn,
}

#[derive(Deserialize, Clone, PartialEq)]
struct YoloOwn {
    allowed: bool,
    enabled: bool,
}

#[derive(Deserialize, Clone, Copy, PartialEq)]
struct AskBefore {
    delete: bool,
    send: bool,
}

/// What the auto-approve dialog says. It promises a question only for a switch known to be on.
fn auto_approve_warning(ask: Option<AskBefore>) -> &'static str {
    match ask.map(|a| (a.delete, a.send)) {
        Some((true, true)) => {
            "Moss runs changes without asking. Deleting and sending outside still ask."
        }
        Some((true, false)) => "Moss runs changes without asking. Deleting still asks.",
        Some((false, true)) => "Moss runs changes without asking. Sending outside still asks.",
        _ => "Moss runs changes without asking.",
    }
}

/// Clears a refusal once the person edits the field it answered.
fn clear_refusal(store: ActionStore, key: &'static str) {
    if matches!(store.state(key).get_untracked(), ActionState::Failed { .. }) {
        store.set(key, ActionState::Idle);
    }
}

#[component]
pub fn AssistantPane() -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let saved = RwSignal::new(None::<Assistant>);
    let name = RwSignal::new(String::new());
    let answers = RwSignal::new(String::from("balanced"));
    let instructions = RwSignal::new(String::new());
    let told = RwSignal::new(None::<String>);
    let told_open = RwSignal::new(false);
    let yolo = RwSignal::new(None::<Yolo>);
    let confirm = RwSignal::new(false);
    let ask = RwSignal::new(None::<AskBefore>);
    let error = RwSignal::new(None::<String>);

    let show = move |view: Assistant| {
        name.set(view.name.clone());
        answers.set(view.answers.clone());
        instructions.set(view.instructions.clone());
        saved.set(Some(view));
    };
    // A save settles only its own field, so unsaved typing elsewhere on the pane survives.
    let settle = move |key: &str, view: Assistant| {
        match key {
            "assistant:name" => name.set(view.name.clone()),
            "assistant:answers" => answers.set(view.answers.clone()),
            _ => instructions.set(view.instructions.clone()),
        }
        saved.set(Some(view));
    };
    let load_told = move || {
        spawn_local(async move {
            if let Ok(v) = crate::api::get_json::<Value>("/api/me/assistant/told").await {
                told.set(v["told"].as_str().map(str::to_owned));
            }
        });
    };
    let load = move || {
        spawn_local(async move {
            match crate::api::get_json::<Assistant>("/api/me/assistant").await {
                Ok(view) => {
                    error.set(None);
                    show(view);
                }
                Err(message) => error.set(Some(message)),
            }
        });
    };
    let load_yolo = move || {
        spawn_local(async move {
            if let Ok(view) = crate::api::get_json::<Yolo>("/api/me/yolo").await {
                yolo.set(Some(view));
            }
        });
    };
    let load_ask = move || {
        spawn_local(async move {
            match crate::api::get_json::<AskBefore>("/api/me/ask-before").await {
                Ok(view) => ask.set(Some(view)),
                Err(message) => error.set(Some(message)),
            }
        });
    };
    load();
    load_told();
    load_yolo();
    load_ask();

    // One field per save. The reply is the saved whole; only the saved field takes it.
    let save = move |key: &'static str, path: &'static str, body: Value, done: &'static str| {
        if store.is_busy(key) {
            return;
        }
        let before = saved.get_untracked();
        store.working(key, "Saving");
        spawn_local(async move {
            let outcome = send(Method::PUT, path, Some(body)).await;
            let outcome = match outcome {
                Ok(v) => match serde_json::from_value::<Assistant>(v) {
                    Ok(view) => {
                        settle(key, view);
                        load_told();
                        Ok(done.to_string())
                    }
                    Err(_) => Err(ActionFailure::Unconfirmed),
                },
                Err(ActionFailure::Refused(why)) => {
                    // The answer length reverts; typed text stays so it can be fixed.
                    if key == "assistant:answers" {
                        if let Some(before) = before {
                            answers.set(before.answers);
                        }
                    }
                    Err(ActionFailure::Refused(why))
                }
                Err(other) => Err(other),
            };
            store.finish(key, outcome, "Saved", true, "Assistant");
        });
    };
    let save_name = move || {
        save(
            "assistant:name",
            "/api/me/assistant",
            json!({ "name": name.get_untracked() }),
            "Name saved",
        )
    };
    let save_answers = move |next: String| {
        answers.set(next.clone());
        save(
            "assistant:answers",
            "/api/me/assistant",
            json!({ "answers": next }),
            "Answer length saved",
        )
    };
    let save_instructions = move || {
        save(
            "assistant:instructions",
            "/api/me/assistant/instructions",
            json!({ "instructions": instructions.get_untracked() }),
            INSTRUCTIONS_DONE,
        )
    };
    let check = Callback::new(move |_| {
        for key in [
            "assistant:name",
            "assistant:answers",
            "assistant:instructions",
        ] {
            if matches!(store.state(key).get_untracked(), ActionState::Unknown) {
                store.set(key, ActionState::Idle);
            }
        }
        load();
    });

    let set_yolo = move |next: bool| {
        confirm.set(false);
        if store.is_busy("assistant:yolo") {
            return;
        }
        store.working("assistant:yolo", "Saving");
        spawn_local(async move {
            let outcome = send(
                Method::PUT,
                "/api/me/yolo",
                Some(json!({ "enabled": next })),
            )
            .await;
            let outcome = outcome.and_then(|v| {
                let view =
                    serde_json::from_value::<Yolo>(v).map_err(|_| ActionFailure::Unconfirmed)?;
                let on = view.own.enabled;
                yolo.set(Some(view));
                Ok(if on {
                    "Auto-approve on"
                } else {
                    "Auto-approve off"
                }
                .to_string())
            });
            store.finish("assistant:yolo", outcome, "Saved", true, "Assistant");
        });
    };

    let set_ask = move |key: &'static str, path: &'static str, next: bool| {
        if store.is_busy(key) {
            return;
        }
        store.working(key, "Saving");
        spawn_local(async move {
            let outcome = send(Method::PUT, path, Some(json!({ "ask": next }))).await;
            let outcome = outcome.and_then(|v| {
                let view = serde_json::from_value::<AskBefore>(v)
                    .map_err(|_| ActionFailure::Unconfirmed)?;
                ask.set(Some(view));
                Ok(if next { "Asking first" } else { "Not asking" }.to_string())
            });
            store.finish(key, outcome, "Saved", true, "Assistant");
        });
    };
    // One row per switch: its store key, route and the value it reads.
    let ask_row = move |label: &'static str,
                        key: &'static str,
                        path: &'static str,
                        read: fn(AskBefore) -> bool| {
        let on = Signal::derive(move || ask.get().is_none_or(read));
        view! {
            <Row label=label>
                <Switch aria_label=label checked=on disabled=busy(store, key)
                    on_change=Callback::new(move |next: bool| set_ask(key, path, next)) />
                <StoredActionStatus key=key
                    on_retry=Callback::new(move |_| set_ask(key, path, !on.get_untracked()))
                    on_check=Callback::new(move |_| {
                        store.set(key, ActionState::Idle);
                        load_ask();
                    }) />
            </Row>
        }
    };

    let name_busy = busy(store, "assistant:name");
    let name_unchanged = Signal::derive(move || {
        saved
            .get()
            .is_some_and(|s| s.name.trim() == name.get().trim())
    });
    let instructions_busy = busy(store, "assistant:instructions");
    let instructions_unchanged = Signal::derive(move || {
        saved
            .get()
            .is_some_and(|s| s.instructions.trim() == instructions.get().trim())
    });
    let yolo_busy = busy(store, "assistant:yolo");
    let failed = Signal::derive(move || error.with(Option::is_some));

    view! {
        <div class="catalog-page you-pane">
            <PaneHead title="Assistant" />
            <Show when=move || failed.get()>
                <LoadFailed message="Assistant settings could not be loaded" />
            </Show>
            <section class="jds-setting-section" aria-labelledby="you-voice" hidden=failed>
                <div class="jds-setting-section__head">
                    <h2 id="you-voice" class="jds-setting-section__title">"Name and voice"</h2>
                </div>
                <Row label="Assistant name" control_id="you-assistant-name">
                    <form class="you-inline" on:submit=move |e| { e.prevent_default(); save_name(); }>
                        <input id="you-assistant-name" class="jds-input" autocomplete="off" maxlength="80"
                            prop:value=move || name.get()
                            on:input=move |e| {
                                name.set(event_target_value(&e));
                                clear_refusal(store, "assistant:name");
                            } />
                        <Button kind=ButtonType::Submit variant=ButtonVariant::Secondary
                            disabled=Signal::derive(move || name_busy.get() || name_unchanged.get())>
                            "Save"
                        </Button>
                    </form>
                    <StoredActionStatus key="assistant:name"
                        on_retry=Callback::new(move |_| save_name())
                        on_check=check />
                </Row>
                <Row label="Answers">
                    <Segmented aria_label="Answer length" value=Signal::from(answers)
                        options=vec![
                            ("concise".into(), "Brief".into()),
                            ("balanced".into(), "Balanced".into()),
                            ("detailed".into(), "Detailed".into()),
                        ]
                        disabled=busy(store, "assistant:answers")
                        on_change=Callback::new(save_answers) />
                    <StoredActionStatus key="assistant:answers"
                        on_retry=Callback::new(move |_| save_answers(answers.get_untracked()))
                        on_check=check />
                </Row>
            </section>
            <section class="jds-setting-section" aria-labelledby="you-standing" hidden=failed>
                <div class="jds-setting-section__head">
                    <h2 id="you-standing" class="jds-setting-section__title">"Standing instructions"</h2>
                </div>
                <Row label="What Moss is told">
                    <DisclosureToggle expanded=Signal::from(told_open) controls="you-told"
                        class="jds-btn jds-btn--quiet jds-btn--sm"
                        on_click=Callback::new(move |_| told_open.update(|open| *open = !*open))>
                        {move || if told_open.get() { "Hide" } else { "Show" }}
                    </DisclosureToggle>
                </Row>
                <Show when=move || told_open.get()>
                    <p id="you-told" class="you-told">
                        {move || told.get().unwrap_or_else(|| "Unavailable right now.".into())}
                    </p>
                </Show>
                <Row label="Your instructions" control_id="you-instructions" wide=true>
                    <form class="you-stack" on:submit=move |e| { e.prevent_default(); save_instructions(); }>
                        <textarea id="you-instructions" class="jds-textarea" rows="4" maxlength="4000"
                            prop:value=move || instructions.get()
                            on:input=move |e| {
                                instructions.set(event_target_value(&e));
                                clear_refusal(store, "assistant:instructions");
                            }></textarea>
                        <Button kind=ButtonType::Submit variant=ButtonVariant::Secondary
                            disabled=Signal::derive(move || instructions_busy.get() || instructions_unchanged.get())>
                            "Save"
                        </Button>
                    </form>
                    <StoredActionStatus key="assistant:instructions"
                        on_retry=Callback::new(move |_| save_instructions())
                        on_check=check />
                </Row>
            </section>
            <section class="jds-setting-section" aria-labelledby="you-approvals" hidden=failed>
                <div class="jds-setting-section__head">
                    <h2 id="you-approvals" class="jds-setting-section__title">"Approvals"</h2>
                </div>
                <Show when=move || yolo.get().is_some_and(|v| v.own.allowed)>
                    <Row label="Auto-approve actions">
                        <Switch aria_label="Auto-approve actions"
                            checked=Signal::derive(move || confirm.get() || yolo.get().is_some_and(|v| v.own.enabled))
                            disabled=yolo_busy
                            on_change=Callback::new(move |next: bool| {
                                if next { confirm.set(true) } else { set_yolo(false) }
                            }) />
                        <Show when=move || yolo.get().is_some_and(|v| !v.instance_enabled)>
                            <p class="jds-caption">"Off for everyone on this server."</p>
                        </Show>
                        <StoredActionStatus key="assistant:yolo"
                            on_retry=Callback::new(move |_| {
                                set_yolo(yolo.get_untracked().is_some_and(|v| !v.own.enabled))
                            })
                            on_check=Callback::new(move |_| {
                                store.set("assistant:yolo", ActionState::Idle);
                                load_yolo();
                            }) />
                    </Row>
                </Show>
                <Show when=move || ask.get().is_some()>
                    {ask_row("Ask before deleting", "assistant:ask-delete",
                        "/api/me/ask-before/delete", |a| a.delete)}
                    {ask_row("Ask before sending", "assistant:ask-send",
                        "/api/me/ask-before/send", |a| a.send)}
                </Show>
            </section>
            <Show when=move || confirm.get()>
                <Dialog title="Turn on auto-approve?" on_close=Callback::new(move |_| confirm.set(false))>
                    <div class="jds-dialog__head">
                        <h2 class="jds-dialog__title">"Turn on auto-approve?"</h2>
                        <p class="jds-dialog__desc">
                            {move || auto_approve_warning(ask.get())}
                        </p>
                    </div>
                    <div class="jds-dialog__foot">
                        <Button variant=ButtonVariant::Quiet on_click=Callback::new(move |_| confirm.set(false))>
                            "Cancel"
                        </Button>
                        <Button variant=ButtonVariant::Danger on_click=Callback::new(move |_| set_yolo(true))>
                            "Turn on"
                        </Button>
                    </div>
                </Dialog>
            </Show>
        </div>
    }
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Schedule {
    target_time: String,
    timezone: String,
    #[serde(default)]
    day_of_week: Option<i64>,
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Digest {
    enabled: bool,
    cadence: String,
    schedule_metadata: Schedule,
    available: bool,
    unavailable_reason: Option<String>,
}

#[derive(Deserialize)]
struct DigestReply {
    digest: Digest,
}

#[derive(Deserialize, Clone, PartialEq)]
struct Zone {
    id: String,
    label: String,
}

#[derive(Deserialize)]
struct Zones {
    zones: Vec<Zone>,
}

const DAYS: [&str; 7] = [
    "Sunday",
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
];

fn digest_body(d: &Digest) -> Value {
    let mut meta = json!({
        "targetTime": d.schedule_metadata.target_time,
        "timezone": d.schedule_metadata.timezone,
    });
    if d.cadence == "weekly" {
        meta["dayOfWeek"] = json!(d.schedule_metadata.day_of_week.unwrap_or(1));
    }
    json!({ "digest": { "enabled": d.enabled, "cadence": d.cadence, "scheduleMetadata": meta } })
}

fn unavailable_text(code: Option<&str>) -> &'static str {
    match code {
        Some("no_email_connector") => "Connect an email account first",
        _ => "Turn on alerts for a module first.",
    }
}

fn times() -> Vec<String> {
    (0..48)
        .map(|half| format!("{:02}:{:02}", half / 2, (half % 2) * 30))
        .collect()
}

#[component]
pub fn AlertsPane() -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let level = RwSignal::new(String::from("balanced"));
    let digest = RwSignal::new(None::<Digest>);
    let zones = RwSignal::new(Vec::<Zone>::new());
    let error = RwSignal::new(None::<String>);

    let load_level = move || {
        spawn_local(async move {
            if let Ok(v) = crate::api::get_json::<Value>("/api/me/notification-sensitivity").await {
                if let Some(saved) = v["sensitivity"].as_str() {
                    level.set(saved.to_owned());
                }
            }
        });
    };
    let load_digest = move || {
        spawn_local(async move {
            match crate::api::get_json::<DigestReply>("/api/me/notification-digest-preference")
                .await
            {
                Ok(reply) => {
                    error.set(None);
                    digest.set(Some(reply.digest));
                }
                Err(message) => error.set(Some(message)),
            }
        });
    };
    load_level();
    load_digest();
    spawn_local(async move {
        if let Ok(list) = crate::api::get_json::<Zones>("/api/me/locale").await {
            zones.set(list.zones);
        }
    });

    let save_level = move |next: String| {
        if store.is_busy("alerts:level") {
            return;
        }
        let before = level.get_untracked();
        level.set(next.clone());
        store.working("alerts:level", "Saving");
        spawn_local(async move {
            let outcome = send(
                Method::PUT,
                "/api/me/notification-sensitivity",
                Some(json!({ "sensitivity": next })),
            )
            .await;
            if let Err(ActionFailure::Refused(_)) = outcome {
                level.set(before);
            }
            store.finish(
                "alerts:level",
                outcome.map(|_| "Alert level saved".to_string()),
                "Saved",
                true,
                "Alerts",
            );
        });
    };

    // The digest saves as a whole; each row changes one field of it.
    let save_digest = move |key: &'static str,
                            done: &'static str,
                            change: fn(&mut Digest, String),
                            value: String| {
        if store.is_busy(key) {
            return;
        }
        let Some(before) = digest.get_untracked() else {
            return;
        };
        let mut next = before.clone();
        change(&mut next, value);
        digest.set(Some(next.clone()));
        store.working(key, "Saving");
        spawn_local(async move {
            let outcome = send(
                Method::PUT,
                "/api/me/notification-digest-preference",
                Some(digest_body(&next)),
            )
            .await;
            let outcome = match outcome {
                Ok(v) => match serde_json::from_value::<DigestReply>(v) {
                    Ok(reply) => {
                        digest.set(Some(reply.digest));
                        Ok(done.to_string())
                    }
                    Err(_) => Err(ActionFailure::Unconfirmed),
                },
                Err(ActionFailure::Refused(why)) => {
                    digest.set(Some(before));
                    Err(ActionFailure::Refused(why))
                }
                Err(other) => Err(other),
            };
            store.finish(key, outcome, "Saved", true, "Alerts");
        });
    };
    let set_on: fn(&mut Digest, String) = |d, v| d.enabled = v == "on";
    let set_cadence: fn(&mut Digest, String) = |d, v| d.cadence = v;
    let set_day: fn(&mut Digest, String) = |d, v| d.schedule_metadata.day_of_week = v.parse().ok();
    let set_time: fn(&mut Digest, String) = |d, v| d.schedule_metadata.target_time = v;
    let set_zone: fn(&mut Digest, String) = |d, v| d.schedule_metadata.timezone = v;

    let field = move |pick: fn(&Digest) -> String| {
        Signal::derive(move || digest.get().map(|d| pick(&d)).unwrap_or_default())
    };
    let cadence = field(|d| d.cadence.clone());
    let time = field(|d| d.schedule_metadata.target_time.clone());
    let zone = field(|d| d.schedule_metadata.timezone.clone());
    let day = field(|d| d.schedule_metadata.day_of_week.unwrap_or(1).to_string());
    let on = Signal::derive(move || digest.get().is_some_and(|d| d.enabled));
    let check = move |key: &'static str| {
        Callback::new(move |_| {
            store.set(key, ActionState::Idle);
            load_digest();
        })
    };
    let check_level = Callback::new(move |_| {
        store.set("alerts:level", ActionState::Idle);
        load_level();
    });

    let digest_busy = busy(store, "alerts:digest");
    let blocked = Signal::derive(move || digest.get().is_some_and(|d| !d.available && !d.enabled));
    let reason = Signal::derive(move || {
        digest
            .get()
            .filter(|d| !d.available)
            .map(|d| unavailable_text(d.unavailable_reason.as_deref()))
    });
    // Rows mount once the digest loads, so their status lines survive each save.
    let loaded = Memo::new(move |_| digest.with(Option::is_some));
    let digest_rows = move || {
        if !loaded.get() {
            return view! {
                <SectionWait what="the email digest" failed=Signal::derive(move || error.with(Option::is_some)) />
            }
            .into_any();
        }
        view! {
            <Row label="Email digest">
                <Switch aria_label="Email digest" checked=on
                    disabled=Signal::derive(move || blocked.get() || digest_busy.get())
                    on_change=Callback::new(move |next: bool| {
                        save_digest("alerts:digest", if next { "Digest on" } else { "Digest off" },
                            set_on, if next { "on".into() } else { "off".into() })
                    }) />
                {move || reason.get().map(|text| view! { <p class="jds-caption">{text}</p> })}
                <StoredActionStatus key="alerts:digest"
                    on_retry=Callback::new(move |_| {
                        let next = if on.get_untracked() { "on" } else { "off" };
                        save_digest("alerts:digest", "Digest saved", set_on, next.into())
                    })
                    on_check=check("alerts:digest") />
            </Row>
            <Show when=move || on.get()>
                <Row label="How often">
                    <Segmented aria_label="Digest frequency" value=cadence
                        options=vec![("daily".into(), "Daily".into()), ("weekly".into(), "Weekly".into())]
                        on_change=Callback::new(move |next| save_digest("alerts:cadence", "Frequency saved", set_cadence, next)) />
                    <StoredActionStatus key="alerts:cadence"
                        on_retry=Callback::new(move |_| save_digest("alerts:cadence", "Frequency saved", set_cadence, cadence.get_untracked()))
                        on_check=check("alerts:cadence") />
                </Row>
                <Show when=move || cadence.get() == "weekly">
                    <Row label="Day" control_id="you-digest-day">
                        <span class="jds-selectwrap">
                            <select id="you-digest-day" class="jds-select" prop:value=day
                                on:change=move |e| save_digest("alerts:day", "Day saved", set_day, event_target_value(&e))>
                                {DAYS.iter().enumerate().map(|(i, name)| {
                                    let id = i.to_string();
                                    let selected = id == day.get_untracked();
                                    view! { <option value=id selected=selected>{*name}</option> }
                                }).collect_view()}
                            </select>
                        </span>
                        <StoredActionStatus key="alerts:day"
                            on_retry=Callback::new(move |_| save_digest("alerts:day", "Day saved", set_day, day.get_untracked()))
                            on_check=check("alerts:day") />
                    </Row>
                </Show>
                <Row label="Time" control_id="you-digest-time">
                    <span class="jds-selectwrap">
                        <select id="you-digest-time" class="jds-select" prop:value=time
                            on:change=move |e| save_digest("alerts:time", "Time saved", set_time, event_target_value(&e))>
                            {move || {
                                let now = time.get();
                                let mut list = times();
                                if !list.contains(&now) && !now.is_empty() {
                                    list.insert(0, now.clone());
                                }
                                list.into_iter().map(|t| {
                                    let selected = t == now;
                                    view! { <option value=t.clone() selected=selected>{t.clone()}</option> }
                                }).collect_view()
                            }}
                        </select>
                    </span>
                    <StoredActionStatus key="alerts:time"
                        on_retry=Callback::new(move |_| save_digest("alerts:time", "Time saved", set_time, time.get_untracked()))
                        on_check=check("alerts:time") />
                </Row>
                <Row label="Time zone" control_id="you-digest-zone">
                    <span class="jds-selectwrap">
                        <select id="you-digest-zone" class="jds-select" prop:value=zone
                            on:change=move |e| save_digest("alerts:zone", "Time zone saved", set_zone, event_target_value(&e))>
                            {move || {
                                let now = zone.get();
                                let mut list = zones.get();
                                if !list.iter().any(|z| z.id == now) && !now.is_empty() {
                                    list.insert(0, Zone { id: now.clone(), label: now.replace('_', " ") });
                                }
                                list.into_iter().map(|z| {
                                    let selected = z.id == now;
                                    view! { <option value=z.id selected=selected>{z.label}</option> }
                                }).collect_view()
                            }}
                        </select>
                    </span>
                    <StoredActionStatus key="alerts:zone"
                        on_retry=Callback::new(move |_| save_digest("alerts:zone", "Time zone saved", set_zone, zone.get_untracked()))
                        on_check=check("alerts:zone") />
                </Row>
            </Show>
        }
        .into_any()
    };

    view! {
        <div class="catalog-page you-pane">
            <PaneHead title="Alerts" />
            <section class="jds-setting-section" aria-labelledby="you-in-moss">
                <div class="jds-setting-section__head">
                    <h2 id="you-in-moss" class="jds-setting-section__title">"In Moss"</h2>
                </div>
                <Row label="Speaking up">
                    <Segmented aria_label="Push level" value=Signal::from(level)
                        options=vec![
                            ("quiet".into(), "Quiet".into()),
                            ("balanced".into(), "Balanced".into()),
                            ("proactive".into(), "Proactive".into()),
                        ]
                        disabled=busy(store, "alerts:level")
                        on_change=Callback::new(save_level) />
                    <StoredActionStatus key="alerts:level"
                        on_retry=Callback::new(move |_| save_level(level.get_untracked()))
                        on_check=check_level />
                </Row>
            </section>
            <section class="jds-setting-section" aria-labelledby="you-digest">
                <div class="jds-setting-section__head">
                    <h2 id="you-digest" class="jds-setting-section__title">"By email"</h2>
                </div>
                {digest_rows}
            </section>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_dialog_promises_only_the_questions_that_are_on() {
        let says = |delete, send| auto_approve_warning(Some(AskBefore { delete, send }));
        assert!(says(true, true).ends_with("Deleting and sending outside still ask."));
        assert!(says(true, false).ends_with("Deleting still asks."));
        assert!(says(false, true).ends_with("Sending outside still asks."));
        for quiet in [says(false, false), auto_approve_warning(None)] {
            assert_eq!(quiet, "Moss runs changes without asking.");
        }
    }
}
