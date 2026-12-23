//! Settings / This server / Updates: version, Check now, Install, and server health.
//!
//! Admin only. The server refuses members on every route this pane calls.

use crate::pane_head::PaneHead;
use crate::you_settings::{send_within, Row};
use gloo_net::http::{Method, Request};
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_module_ui::{
    ActionFailure, ActionProgress, ActionState, ActionStore, Badge, BadgeTone, Button,
    ButtonVariant, Dialog, StepState, StoredActionStatus,
};
use serde::Deserialize;

const KEY: &str = "updates:version";
/// The server waits up to 90 s for the feed.
const CHECK_TIMEOUT_MS: u32 = 100_000;
const POLL_MS: u64 = 1_500;
/// A restart that takes longer than this is reported as unconfirmed.
const POLL_LIMIT: u32 = 400;

#[derive(Deserialize, Clone, PartialEq, Default)]
struct Install {
    state: String,
    #[serde(default)]
    version: Option<String>,
    #[serde(default)]
    finished: Option<u32>,
    #[serde(default)]
    message: Option<String>,
}

#[derive(Deserialize, Clone, PartialEq, Default)]
#[serde(rename_all = "camelCase")]
struct VersionRow {
    version: Option<String>,
    checked_at: Option<u64>,
    latest: Option<String>,
    #[serde(default)]
    failed: bool,
    #[serde(default)]
    check_error: Option<String>,
    #[serde(default)]
    busy: Option<String>,
    install: Option<Install>,
    #[serde(default)]
    can_update: bool,
}

impl VersionRow {
    /// Why the last check failed, in the server's plain words.
    fn check_failure(&self) -> Option<String> {
        self.failed.then(|| {
            self.check_error
                .clone()
                .unwrap_or_else(|| "Couldn't check for updates.".into())
        })
    }

    /// The found release, when it is newer than the running one.
    fn ready(&self) -> Option<String> {
        self.latest
            .clone()
            .filter(|latest| Some(latest) != self.version.as_ref())
    }
}

#[derive(Deserialize, Clone, PartialEq)]
struct Disk {
    name: String,
    free: Option<u64>,
    total: Option<u64>,
}

#[derive(Deserialize, Clone, PartialEq)]
struct Database {
    bytes: Option<u64>,
}

#[derive(Deserialize, Clone, PartialEq)]
struct Helper {
    name: String,
    state: String,
}

#[derive(Deserialize, Clone, PartialEq)]
#[serde(rename_all = "camelCase")]
struct Health {
    started_at: u64,
    now: u64,
    disks: Vec<Disk>,
    database: Database,
    helpers: Vec<Helper>,
}

/// How a poll during an install went.
enum Poll {
    Row(VersionRow),
    /// The server is stopped, restarting or fenced for the update.
    Away,
}

async fn poll_row() -> Poll {
    let Ok(response) = Request::get("/api/updates").send().await else {
        return Poll::Away;
    };
    if !response.ok() {
        return Poll::Away;
    }
    match response.json::<VersionRow>().await {
        Ok(row) => Poll::Row(row),
        Err(_) => Poll::Away,
    }
}

fn clock(unix: u64) -> String {
    let date = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(unix as f64 * 1000.0));
    format!("{:02}:{:02}", date.get_hours(), date.get_minutes())
}

/// The updater journals six records; the screen shows four steps.
fn steps(finished: u32, away: bool) -> Vec<(String, StepState)> {
    let reached = if away { finished.max(2) } else { finished };
    let mark = |done: bool, now: bool| match (done, now) {
        (true, _) => StepState::Done,
        (false, true) => StepState::Now,
        _ => StepState::Next,
    };
    vec![
        ("Downloaded".into(), mark(reached >= 1, reached == 0)),
        (
            "Checked the signature".into(),
            mark(reached >= 2, reached == 1),
        ),
        (
            "Installing".into(),
            mark(reached >= 5, (2..5).contains(&reached)),
        ),
        ("Restarting Moss".into(), mark(reached >= 6, reached == 5)),
    ]
}

fn size(bytes: u64) -> String {
    const GB: f64 = 1_073_741_824.0;
    const MB: f64 = 1_048_576.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else {
        format!("{:.0} MB", (b / MB).max(1.0))
    }
}

fn uptime(seconds: u64) -> String {
    let plural = |n: u64, unit: &str| format!("{n} {unit}{}", if n == 1 { "" } else { "s" });
    match seconds {
        s if s >= 86_400 => plural(s / 86_400, "day"),
        s if s >= 3_600 => plural(s / 3_600, "hour"),
        s => plural((s / 60).max(1), "minute"),
    }
}

/// A plain status line with a coloured dot.
fn indicator(tone: &'static str, text: String) -> impl IntoView {
    view! {
        <span class=format!("jds-indicator jds-indicator--{tone}")>
            <span class="jds-indicator__dot"></span>
            {text}
        </span>
    }
}

fn disk_line(disk: &Disk) -> (&'static str, String) {
    match (disk.free, disk.total) {
        (Some(free), Some(total)) if total > 0 => {
            let used = 100 - (free.saturating_mul(100) / total).min(100);
            let tone = match used {
                u if u >= 95 => "error",
                u if u >= 90 => "drift",
                _ => "ready",
            };
            (tone, format!("{used}% used, {} free", size(free)))
        }
        _ => ("error", "Couldn't read".into()),
    }
}

fn helper_line(state: &str) -> (&'static str, &'static str) {
    match state {
        "running" => ("ready", "Running"),
        "starting" => ("idle", "Starting"),
        "stuck" => ("error", "Not responding"),
        "queue" => ("drift", "Can't reach its queue"),
        "stopped" => ("error", "Stopped"),
        _ => ("idle", "Off"),
    }
}

#[component]
pub fn UpdatesPane() -> impl IntoView {
    let store = expect_context::<ActionStore>();
    let row = RwSignal::new(None::<VersionRow>);
    let health = RwSignal::new(None::<Health>);
    let load_error = RwSignal::new(None::<String>);
    let health_error = RwSignal::new(None::<String>);
    // Install progress: (finished records, server away). `None` when no install is running.
    let progress = RwSignal::new(None::<(u32, bool)>);
    let confirm = RwSignal::new(false);
    let polls = RwSignal::new(0u32);

    let load_health = move || {
        spawn_local(async move {
            match crate::api::get_json::<Health>("/api/server/health").await {
                Ok(next) => {
                    health_error.set(None);
                    health.set(Some(next));
                }
                Err(message) => health_error.set(Some(message)),
            }
        });
    };

    // Polls until the install settles. Stops by itself once the pane is gone.
    fn watch(
        store: ActionStore,
        row: RwSignal<Option<VersionRow>>,
        progress: RwSignal<Option<(u32, bool)>>,
        polls: RwSignal<u32>,
        reload: Callback<()>,
    ) {
        set_timeout(
            move || {
                if progress.try_get_untracked().flatten().is_none() {
                    return;
                }
                spawn_local(async move {
                    let count = polls.try_get_untracked().unwrap_or(0) + 1;
                    polls.try_set(count);
                    let last = progress.try_get_untracked().flatten().map_or(0, |p| p.0);
                    match poll_row().await {
                        Poll::Row(next) => {
                            let install = next.install.clone().unwrap_or_default();
                            row.try_set(Some(next.clone()));
                            match install.state.as_str() {
                                "running" => {
                                    progress.try_set(Some((install.finished.unwrap_or(0), false)));
                                }
                                "done" => {
                                    progress.try_set(None);
                                    let version =
                                        install.version.or(next.version).unwrap_or_default();
                                    store.finish(
                                        KEY,
                                        Ok(format!("Updated to {version}")),
                                        "Updated",
                                        true,
                                        "Updates",
                                    );
                                    reload.run(());
                                    return;
                                }
                                "failed" => {
                                    progress.try_set(None);
                                    let text = install.message.unwrap_or_else(|| {
                                        "The update stopped before it finished.".into()
                                    });
                                    store.finish(
                                        KEY,
                                        Err(ActionFailure::Refused(text)),
                                        "Updated",
                                        true,
                                        "Updates",
                                    );
                                    return;
                                }
                                _ => {
                                    progress.try_set(None);
                                    store.finish(
                                        KEY,
                                        Err(ActionFailure::Unconfirmed),
                                        "Updated",
                                        true,
                                        "Updates",
                                    );
                                    return;
                                }
                            }
                        }
                        Poll::Away => {
                            progress.try_set(Some((last, true)));
                        }
                    }
                    if count >= POLL_LIMIT {
                        progress.try_set(None);
                        store.finish(
                            KEY,
                            Err(ActionFailure::Unconfirmed),
                            "Updated",
                            true,
                            "Updates",
                        );
                        return;
                    }
                    watch(store, row, progress, polls, reload);
                });
            },
            std::time::Duration::from_millis(POLL_MS),
        );
    }

    let load_row = move || {
        spawn_local(async move {
            match crate::api::get_json::<VersionRow>("/api/updates").await {
                Ok(next) => {
                    load_error.set(None);
                    // The status line opens on the saved state unless an action just used it.
                    if matches!(store.state(KEY).get_untracked(), ActionState::Idle) {
                        let install = next.install.clone().unwrap_or_default();
                        if install.state == "failed" && next.ready().is_some() {
                            store.set(
                                KEY,
                                ActionState::Failed {
                                    text: install.message.unwrap_or_default(),
                                    retry: true,
                                },
                            );
                        } else if next.failed {
                            store.set(
                                KEY,
                                ActionState::Failed {
                                    text: next.check_failure().unwrap_or_default(),
                                    retry: true,
                                },
                            );
                        } else if let Some(at) = next.checked_at {
                            store.set(
                                KEY,
                                ActionState::Settled {
                                    text: "Checked".into(),
                                    time: clock(at),
                                },
                            );
                        }
                    }
                    if let Some(install) = next.install.as_ref().filter(|i| i.state == "running") {
                        if progress.get_untracked().is_none() {
                            progress.set(Some((install.finished.unwrap_or(0), false)));
                            polls.set(0);
                            let reload = Callback::new(move |_| load_health());
                            watch(store, row, progress, polls, reload);
                        }
                    }
                    row.set(Some(next));
                }
                Err(message) => load_error.set(Some(message)),
            }
        });
    };
    load_row();
    load_health();

    let check_now = move || {
        if store.is_busy(KEY) || progress.get_untracked().is_some() {
            return;
        }
        store.working(KEY, "Checking for updates");
        spawn_local(async move {
            let outcome =
                send_within(Method::POST, "/api/updates/check", None, CHECK_TIMEOUT_MS).await;
            let outcome = match outcome {
                Ok(value) => match serde_json::from_value::<VersionRow>(value) {
                    Ok(next) => {
                        let text = match next.ready() {
                            Some(latest) => format!("Found {latest}"),
                            None => "Up to date".into(),
                        };
                        let outcome = match (next.busy.clone(), next.check_failure()) {
                            (Some(busy), _) => Err(ActionFailure::Refused(busy)),
                            (None, Some(why)) => Err(ActionFailure::Refused(why)),
                            (None, None) => Ok(text),
                        };
                        row.set(Some(next));
                        outcome
                    }
                    Err(_) => Err(ActionFailure::Unconfirmed),
                },
                Err(failure) => Err(failure),
            };
            store.finish(KEY, outcome, "Checked", true, "Updates");
        });
    };

    let install_now = move || {
        confirm.set(false);
        if store.is_busy(KEY) || progress.get_untracked().is_some() {
            return;
        }
        store.set(KEY, ActionState::Idle);
        progress.set(Some((0, false)));
        spawn_local(async move {
            match send_within(Method::POST, "/api/updates/install", None, 15_000).await {
                Ok(_) => {
                    polls.set(0);
                    let reload = Callback::new(move |_| load_health());
                    watch(store, row, progress, polls, reload);
                }
                Err(failure) => {
                    progress.set(None);
                    store.finish(KEY, Err(failure), "Updated", true, "Updates");
                }
            }
        });
    };

    let checking = crate::you_settings::busy(store, KEY);
    let installing = Signal::derive(move || progress.get().is_some());
    let ready = Signal::derive(move || row.get().and_then(|r| r.ready()));
    let retry = Callback::new(move |_| {
        if ready.get_untracked().is_some()
            && row
                .get_untracked()
                .and_then(|r| r.install)
                .is_some_and(|i| i.state == "failed")
        {
            confirm.set(true);
        } else {
            check_now();
        }
    });
    let check_again = Callback::new(move |_| {
        store.set(KEY, ActionState::Idle);
        load_row();
    });

    let version_row = move || {
        let Some(current) = row.get() else {
            return load_error
                .get()
                .map(|message| view! { <p class="jds-hint jds-hint--error" role="alert">{message}</p> })
                .into_any();
        };
        let Some(version) = current.version.clone() else {
            return view! {
                <Row label="Moss">
                    <span>"Development build"</span>
                    <p class="jds-caption">"This copy can't update itself."</p>
                </Row>
            }
            .into_any();
        };
        let badge = move || {
            if installing.get() {
                return None;
            }
            Some(match ready.get() {
                Some(latest) => {
                    view! { <Badge tone=BadgeTone::Amber>{format!("{latest} is ready")}</Badge> }
                        .into_any()
                }
                None if current.checked_at.is_some() && !current.failed => {
                    view! { <Badge tone=BadgeTone::Forest>"Up to date"</Badge> }.into_any()
                }
                None => ().into_any(),
            })
        };
        let can_update = current.can_update;
        let action = move || {
            if installing.get() || !can_update {
                return ().into_any();
            }
            match ready.get() {
                Some(_) => view! {
                    <Button variant=ButtonVariant::Primary disabled=checking
                        on_click=Callback::new(move |_| confirm.set(true))>
                        "Install and restart"
                    </Button>
                }
                .into_any(),
                None => view! {
                    <Button variant=ButtonVariant::Secondary disabled=checking
                        on_click=Callback::new(move |_| check_now())>
                        "Check now"
                    </Button>
                }
                .into_any(),
            }
        };
        let status = move || match progress.get() {
            Some((finished, away)) => {
                let target = ready.get().unwrap_or_default();
                let label = if away {
                    "Moss is restarting".to_string()
                } else {
                    format!("Installing {target}")
                };
                view! { <ActionProgress label=label steps=steps(finished, away) /> }.into_any()
            }
            None => view! { <StoredActionStatus key=KEY on_retry=retry on_check=check_again /> }
                .into_any(),
        };
        view! {
            <Row label="Moss">
                <span class="you-inline">
                    <span>{version}</span>
                    {badge}
                    {action}
                </span>
                {(!can_update).then(|| view! { <p class="jds-caption">"Updates aren't set up on this server."</p> })}
                {status}
            </Row>
        }
        .into_any()
    };

    let health_rows = move || {
        let Some(h) = health.get() else {
            return health_error
                .get()
                .map(|message| view! { <p class="jds-hint jds-hint--error" role="alert">{message}</p> })
                .into_any();
        };
        let database = match h.database.bytes {
            Some(bytes) => indicator("ready", format!("Working, {}", size(bytes))).into_any(),
            None => indicator("error", "Couldn't reach it".into()).into_any(),
        };
        view! {
            <Row label="Running for">
                <span>{uptime(h.now.saturating_sub(h.started_at))}</span>
            </Row>
            <Row label="Database">{database}</Row>
            {h.helpers.into_iter().map(|helper| {
                let (tone, text) = helper_line(&helper.state);
                view! { <Row label=helper.name>{indicator(tone, text.into())}</Row> }
            }).collect_view()}
            {h.disks.into_iter().map(|disk| {
                let (tone, text) = disk_line(&disk);
                view! { <Row label=disk.name>{indicator(tone, text)}</Row> }
            }).collect_view()}
        }
        .into_any()
    };

    view! {
        <div class="catalog-page you-pane updates-pane">
            <PaneHead title="Updates" />
            <section class="jds-setting-section" aria-labelledby="updates-version">
                <div class="jds-setting-section__head">
                    <h2 id="updates-version" class="jds-setting-section__title">"Version"</h2>
                </div>
                {version_row}
            </section>
            <section class="jds-setting-section" aria-labelledby="updates-health">
                <div class="jds-setting-section__head">
                    <h2 id="updates-health" class="jds-setting-section__title">"Health"</h2>
                </div>
                {health_rows}
            </section>
            <Show when=move || confirm.get()>
                {move || {
                    let target = ready.get_untracked().unwrap_or_default();
                    let title = format!("Install Moss {target}?");
                    let cancel = Callback::new(move |_| confirm.set(false));
                    view! {
                        <Dialog title=title.clone() on_close=cancel>
                            <div class="jds-dialog__head">
                                <h2 class="jds-dialog__title">{title.clone()}</h2>
                            </div>
                            <div class="jds-dialog__body">
                                <p>"Moss backs up, installs the update, then restarts. It is offline for a few minutes."</p>
                            </div>
                            <div class="jds-dialog__foot">
                                <Button variant=ButtonVariant::Quiet on_click=Callback::new(move |_| confirm.set(false))>"Cancel"</Button>
                                <Button variant=ButtonVariant::Primary on_click=Callback::new(move |_| install_now())>
                                    "Install and restart"
                                </Button>
                            </div>
                        </Dialog>
                    }
                }}
            </Show>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn six_journal_records_fold_into_four_steps() {
        let states = |n, away| {
            steps(n, away)
                .into_iter()
                .map(|(_, s)| s)
                .collect::<Vec<_>>()
        };
        use StepState::*;
        assert_eq!(states(0, false), vec![Now, Next, Next, Next]);
        assert_eq!(states(2, false), vec![Done, Done, Now, Next]);
        assert_eq!(states(4, false), vec![Done, Done, Now, Next]);
        assert_eq!(states(5, false), vec![Done, Done, Done, Now]);
        assert_eq!(states(6, false), vec![Done, Done, Done, Done]);
        // A stopped server has passed the signature check.
        assert_eq!(states(0, true), vec![Done, Done, Now, Next]);
    }

    #[test]
    fn sizes_and_uptime_read_plainly() {
        assert_eq!(size(1_610_612_736), "1.5 GB");
        assert_eq!(size(10), "1 MB");
        assert_eq!(uptime(30), "1 minute");
        assert_eq!(uptime(7_200), "2 hours");
        assert_eq!(uptime(86_400 * 3 + 5), "3 days");
        let full = Disk {
            name: "Data folder".into(),
            free: Some(4),
            total: Some(100),
        };
        assert_eq!(disk_line(&full).0, "error");
        let fine = Disk {
            name: "Data folder".into(),
            free: Some(59),
            total: Some(100),
        };
        assert!(disk_line(&fine).1.starts_with("41% used"));
        let unread = Disk {
            name: "Backup folder".into(),
            free: None,
            total: None,
        };
        assert_eq!(disk_line(&unread).1, "Couldn't read");
    }

    #[test]
    fn a_failed_check_shows_its_cause_and_keeps_the_found_release() {
        let row = VersionRow {
            version: Some("0.9.4".into()),
            latest: Some("0.9.5".into()),
            failed: true,
            check_error: Some("Moss can't reach the internet.".into()),
            ..Default::default()
        };
        assert_eq!(row.ready().as_deref(), Some("0.9.5"));
        assert_eq!(
            row.check_failure().as_deref(),
            Some("Moss can't reach the internet.")
        );
        assert!(VersionRow::default().check_failure().is_none());
    }

    #[test]
    fn only_a_newer_release_is_ready() {
        let row = |latest: Option<&str>| VersionRow {
            version: Some("0.9.4".into()),
            latest: latest.map(Into::into),
            ..Default::default()
        };
        assert_eq!(row(Some("0.9.5")).ready().as_deref(), Some("0.9.5"));
        assert!(row(Some("0.9.4")).ready().is_none());
        assert!(row(None).ready().is_none());
    }
}
