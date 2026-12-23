//! Confirmation on every action: the status line under a control, progress for long actions,
//! and toasts for results that arrive after the person has left.
//!
//! `ActionStore` keeps each line's state by key, above the views that show it, so a list that
//! reloads after a save still shows "Saved" under the control that was used.
use leptos::prelude::*;
use std::collections::HashMap;

#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const SETTLE_MS: u32 = 4000;
#[cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]
const TOAST_MS: u32 = 6000;

const WORKING: &str = r#"<path d="M21 12a9 9 0 1 1-6.2-8.6"/>"#;
const CHECK: &str = r#"<path d="M20 6 9 17l-5-5"/>"#;
const ALERT: &str = r#"<circle cx="12" cy="12" r="10"/><path d="M12 8v4"/><path d="M12 16h.01"/>"#;
const HELP: &str = r#"<circle cx="12" cy="12" r="10"/><path d="M9.1 9a3 3 0 0 1 5.8 1c0 2-3 3-3 3"/><path d="M12 17h.01"/>"#;
const CLOSE: &str = r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#;

/// What one status line shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum ActionState {
    #[default]
    Idle,
    Working(String),
    /// Just finished. Settles after a few seconds.
    Done {
        text: String,
        settled: String,
        time: String,
    },
    /// The quiet stamp that stays until the next change: "Saved 11:02".
    Settled {
        text: String,
        time: String,
    },
    Failed {
        text: String,
        retry: bool,
    },
    /// The request timed out or the connection dropped.
    Unknown,
}

/// Why an action did not finish.
#[derive(Clone, Debug, PartialEq)]
pub enum ActionFailure {
    /// The server answered and said no. The text says why in plain words.
    Refused(String),
    /// No answer arrived, so the result is not known.
    Unconfirmed,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ToastItem {
    pub id: u64,
    pub failed: bool,
    pub title: String,
    pub message: String,
}

fn svg(path: &'static str) -> impl IntoView {
    view! {<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"
    stroke-linecap="round" stroke-linejoin="round" aria-hidden="true" inner_html=path></svg>}
}

/// The result line under the control a person used.
#[component]
pub fn ActionStatus(
    #[prop(into)] state: Signal<ActionState>,
    #[prop(optional)] on_retry: Option<Callback<()>>,
    #[prop(optional)] on_check: Option<Callback<()>>,
) -> impl IntoView {
    let link = |label: &'static str, callback: Callback<()>| {
        view! {<button type="button" class="jds-btn jds-btn--link jds-btn--sm"
        on:click=move |_| callback.run(())>{label}</button>}
    };
    move || {
        let (kind, icon, text, time, action) = match state.get() {
            ActionState::Idle => return None,
            ActionState::Working(text) => ("working", Some(WORKING), text, None, None),
            ActionState::Done { text, .. } => ("done", Some(CHECK), text, None, None),
            ActionState::Settled { text, time } => ("settled", None, text, Some(time), None),
            ActionState::Failed { text, retry } => (
                "failed",
                Some(ALERT),
                text,
                None,
                on_retry.filter(|_| retry).map(|c| link("Try again", c)),
            ),
            ActionState::Unknown => (
                "unknown",
                Some(HELP),
                "Couldn't confirm".to_owned(),
                None,
                on_check.map(|c| link("Check again", c)),
            ),
        };
        let role = if kind == "failed" { "alert" } else { "status" };
        Some(view! {
            <p class=format!("jds-action-status jds-action-status--{kind}") role=role data-state=kind>
                <span class="jds-action-status__msg">{icon.map(svg)}{text}</span>
                {time.map(|t| view! {<span class="jds-action-status__time">{t}</span>})}
                {action}
            </p>
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StepState {
    Done,
    Now,
    Next,
}

/// Progress for anything that can take more than 2 seconds: a bar when the count is known,
/// the working line, and the steps.
#[component]
pub fn ActionProgress(
    #[prop(into)] label: Signal<String>,
    #[prop(into, optional)] percent: Signal<Option<u8>>,
    #[prop(into, optional)] steps: Signal<Vec<(String, StepState)>>,
) -> impl IntoView {
    view! {
        <div class="jds-action-progress">
            {move || percent.get().map(|p| {
                let p = p.min(100);
                view! {
                    <div class="jds-progress" role="progressbar" aria-valuemin="0" aria-valuemax="100"
                        aria-valuenow=p.to_string() aria-label=move || label.get()>
                        <div class="jds-progress__fill" style=format!("width:{p}%")></div>
                    </div>
                }
            })}
            <ActionStatus state=Signal::derive(move || ActionState::Working(label.get()))/>
            {move || {
                let steps = steps.get();
                (!steps.is_empty()).then(|| view! {
                    <ol class="jds-steps">
                        {steps.into_iter().map(|(text, step)| {
                            let (class, icon) = match step {
                                StepState::Done => ("done", Some(CHECK)),
                                StepState::Now => ("now", Some(WORKING)),
                                StepState::Next => ("next", None),
                            };
                            view! {
                                <li class=format!("jds-steps__item jds-steps__item--{class}")>
                                    <span class="jds-steps__mark">{icon.map(svg)}</span>{text}
                                </li>
                            }
                        }).collect_view()}
                    </ol>
                })
            }}
        </div>
    }
}

#[derive(Default)]
struct Entry {
    seq: u64,
    state: ActionState,
}

/// Holds every status line's state by key, plus the toasts. Provide one in the frame.
#[derive(Clone, Copy)]
pub struct ActionStore {
    lines: RwSignal<HashMap<String, Entry>>,
    mounted: RwSignal<HashMap<String, usize>>,
    toasts: RwSignal<Vec<ToastItem>>,
    next: StoredValue<u64>,
}

impl Default for ActionStore {
    fn default() -> Self {
        Self::new()
    }
}

impl ActionStore {
    pub fn new() -> Self {
        Self {
            lines: RwSignal::new(HashMap::new()),
            mounted: RwSignal::new(HashMap::new()),
            toasts: RwSignal::new(Vec::new()),
            next: StoredValue::new(0),
        }
    }

    /// Creates a store and provides it to everything below.
    pub fn provide() -> Self {
        let store = Self::new();
        provide_context(store);
        store
    }

    fn bump(&self) -> u64 {
        self.next.update_value(|n| *n += 1);
        self.next.get_value()
    }

    pub fn state(&self, key: &str) -> Signal<ActionState> {
        let lines = self.lines;
        let key = key.to_owned();
        Signal::derive(move || {
            lines.with(|map| map.get(&key).map(|e| e.state.clone()).unwrap_or_default())
        })
    }

    pub fn set(&self, key: &str, state: ActionState) -> u64 {
        let seq = self.bump();
        self.lines.update(|map| {
            map.insert(key.to_owned(), Entry { seq, state });
        });
        seq
    }

    pub fn is_busy(&self, key: &str) -> bool {
        self.lines.with_untracked(|map| {
            matches!(
                map.get(key).map(|e| &e.state),
                Some(ActionState::Working(_))
            )
        })
    }

    pub fn working(&self, key: &str, text: impl Into<String>) {
        self.set(key, ActionState::Working(text.into()));
    }

    /// Records how an action ended. `done` names what changed; `settled` is the quiet word
    /// that stays ("Saved", "Changed"). When nothing on screen shows this key any more, the
    /// result also arrives as a toast titled `place`.
    pub fn finish(
        &self,
        key: &str,
        outcome: Result<String, ActionFailure>,
        settled: &str,
        retry: bool,
        place: &str,
    ) {
        let away = self
            .mounted
            .with_untracked(|m| m.get(key).copied().unwrap_or(0) == 0);
        let (state, toast) = match outcome {
            Ok(text) => (
                ActionState::Done {
                    text: text.clone(),
                    settled: settled.to_owned(),
                    time: now_label(),
                },
                (false, text),
            ),
            Err(ActionFailure::Refused(text)) => (
                ActionState::Failed {
                    text: text.clone(),
                    retry,
                },
                (true, text),
            ),
            Err(ActionFailure::Unconfirmed) => {
                (ActionState::Unknown, (true, "Couldn't confirm".to_owned()))
            }
        };
        let seq = self.set(key, state);
        self.schedule_settle(key.to_owned(), seq);
        if away {
            self.toast(toast.0, place, toast.1);
        }
    }

    /// Done becomes the quiet stamp after a few seconds, unless a newer change replaced it.
    pub fn settle(&self, key: &str, seq: u64) {
        self.lines.update(|map| {
            if let Some(entry) = map.get_mut(key) {
                if entry.seq == seq {
                    if let ActionState::Done { settled, time, .. } = &entry.state {
                        entry.state = ActionState::Settled {
                            text: settled.clone(),
                            time: time.clone(),
                        };
                    }
                }
            }
        });
    }

    #[allow(unused_variables)]
    fn schedule_settle(&self, key: String, seq: u64) {
        #[cfg(target_arch = "wasm32")]
        {
            let store = *self;
            set_timeout(
                move || store.settle(&key, seq),
                std::time::Duration::from_millis(SETTLE_MS.into()),
            );
        }
    }

    pub fn toast(&self, failed: bool, title: &str, message: String) -> u64 {
        let id = self.bump();
        self.toasts.update(|list| {
            list.push(ToastItem {
                id,
                failed,
                title: title.to_owned(),
                message,
            });
        });
        #[cfg(target_arch = "wasm32")]
        if !failed {
            let store = *self;
            set_timeout(
                move || store.dismiss(id),
                std::time::Duration::from_millis(TOAST_MS.into()),
            );
        }
        id
    }

    pub fn dismiss(&self, id: u64) {
        self.toasts.update(|list| list.retain(|t| t.id != id));
    }

    pub fn toasts(&self) -> Signal<Vec<ToastItem>> {
        self.toasts.into()
    }

    fn mount(&self, key: &str) {
        self.mounted
            .update_untracked(|m| *m.entry(key.to_owned()).or_default() += 1);
    }

    fn unmount(&self, key: &str) {
        self.mounted.update_untracked(|m| {
            if let Some(n) = m.get_mut(key) {
                *n = n.saturating_sub(1);
            }
        });
    }
}

/// "11:02" in the browser's local time.
fn now_label() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        let now = js_sys::Date::new_0();
        format!("{:02}:{:02}", now.get_hours(), now.get_minutes())
    }
    #[cfg(not(target_arch = "wasm32"))]
    String::new()
}

/// The status line for one key in the provided `ActionStore`. While it is on screen, results
/// for that key show here and not as a toast.
#[component]
pub fn StoredActionStatus(
    #[prop(into)] key: String,
    #[prop(optional)] on_retry: Option<Callback<()>>,
    #[prop(optional)] on_check: Option<Callback<()>>,
) -> impl IntoView {
    let store = expect_context::<ActionStore>();
    store.mount(&key);
    let state = store.state(&key);
    let owned = key.clone();
    on_cleanup(move || store.unmount(&owned));
    match (on_retry, on_check) {
        (Some(r), Some(c)) => view! {<ActionStatus state on_retry=r on_check=c/>}.into_any(),
        (Some(r), None) => view! {<ActionStatus state on_retry=r/>}.into_any(),
        (None, Some(c)) => view! {<ActionStatus state on_check=c/>}.into_any(),
        (None, None) => view! {<ActionStatus state/>}.into_any(),
    }
}

/// Background results, bottom right. Render once in the frame.
#[component]
pub fn Toasts() -> impl IntoView {
    let store = expect_context::<ActionStore>();
    view! {
        <div class="jds-toasts" aria-live="polite">
            <For each=move || store.toasts().get() key=|t| t.id let:toast>
                {
                    let id = toast.id;
                    let tone = if toast.failed { "error" } else { "ready" };
                    view! {
                        <div class=format!("jds-toast jds-toast--{tone}") role=if toast.failed { "alert" } else { "status" }>
                            <span class="jds-toast__icon">{svg(if toast.failed { ALERT } else { CHECK })}</span>
                            <div class="jds-toast__body">
                                <div class="jds-toast__title">{toast.title}</div>
                                <div class="jds-toast__msg">{toast.message}</div>
                            </div>
                            <button type="button" class="jds-iconbtn jds-iconbtn--sm" aria-label="Dismiss"
                                on:click=move |_| store.dismiss(id)>{svg(CLOSE)}</button>
                        </div>
                    }
                }
            </For>
        </div>
    }
}
