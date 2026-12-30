//! Requests an agent is waiting to have answered. The coordinator chat shows a card for each
//! request in its space, and a board card links to it.

use std::time::Duration;

use gloo_net::http::Request;
use leptos::prelude::*;
use leptos::task::spawn_local;
use moss_module_ui::{Field, FormLabel};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::frame::Icon;
use crate::{api, icons};

const POLL: Duration = Duration::from_secs(3);
const WINDOW_ONLY: &str = "Answer it in the Herdr window.";

#[derive(Deserialize, Clone, PartialEq, Default)]
pub struct AsksData {
    #[serde(default)]
    pub asks: Vec<AgentAsk>,
    #[serde(default)]
    pub waiting: Vec<WaitingAgent>,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct AgentAsk {
    pub id: String,
    pub space_name: String,
    pub coordinator: Option<String>,
    pub task: Option<String>,
    pub task_title: Option<String>,
    pub kind: String,
    pub text: String,
    #[serde(default)]
    pub questions: Vec<Question>,
    #[serde(default)]
    pub cut: bool,
    #[serde(default)]
    pub answerable: bool,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct Question {
    pub text: String,
    pub choices: Vec<String>,
    #[serde(default)]
    pub notes: Vec<ChoiceNote>,
    pub many: bool,
}

#[derive(Deserialize, Clone, PartialEq, Default)]
pub struct ChoiceNote {
    pub description: String,
    pub recommended: bool,
}

impl ChoiceNote {
    fn line(&self) -> Option<String> {
        let text = visible(&self.description);
        match (self.recommended, text.is_empty()) {
            (true, true) => Some("Recommended".into()),
            (true, false) => Some(format!("Recommended. {text}")),
            (false, false) => Some(text),
            (false, true) => None,
        }
    }
}

/// Spells out characters that reorder the text around them, so a command reads as it runs.
fn visible(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{061C}'
            | '\u{200E}'
            | '\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2066}'..='\u{2069}' => {
                format!("[U+{:04X}]", u32::from(c))
            }
            c => c.to_string(),
        })
        .collect()
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct WaitingAgent {
    pub coordinator: Option<String>,
    pub task: Option<String>,
}

/// The polled request list, shared by every card on a screen.
#[derive(Clone, Copy)]
pub struct AsksFeed {
    pub data: RwSignal<AsksData>,
    generation: StoredValue<u64>,
}

impl AsksFeed {
    /// Polls until the calling component is removed.
    pub fn watch() -> Self {
        let feed = Self {
            data: RwSignal::new(AsksData::default()),
            generation: StoredValue::new(0),
        };
        on_cleanup(move || {
            let _ = feed.generation.try_update_value(|g| *g = g.wrapping_add(1));
        });
        feed.refresh();
        feed
    }

    /// Reads the list now and restarts the timer.
    pub fn refresh(self) {
        let Some(next) = self.generation.try_update_value(|g| {
            *g = g.wrapping_add(1);
            *g
        }) else {
            return;
        };
        self.poll(next);
    }

    fn poll(self, generation: u64) {
        spawn_local(async move {
            if self.generation.try_get_value() != Some(generation) {
                return;
            }
            let read = api::get_json::<AsksData>("/api/agents/asks").await;
            if self.generation.try_get_value() != Some(generation) {
                return;
            }
            if let Ok(next) = read {
                if self.data.with_untracked(|current| current != &next) {
                    self.data.set(next);
                }
            }
            set_timeout(
                move || {
                    if self.generation.try_get_value() == Some(generation) {
                        self.poll(generation);
                    }
                },
                POLL,
            );
        });
    }
}

async fn send_answer(id: &str, body: Value) -> Result<(), (u16, String)> {
    let id: String = js_sys::encode_uri_component(id).into();
    let lost = (0, "Could not reach Moss. Try again.".to_string());
    let response = Request::post(&format!("/api/agents/asks/{id}/answer"))
        .json(&body)
        .map_err(|_| lost.clone())?
        .send()
        .await
        .map_err(|_| lost)?;
    if response.ok() {
        return Ok(());
    }
    let status = response.status();
    let message = response
        .json::<Value>()
        .await
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_owned))
        .unwrap_or_else(|| format!("The answer was not sent ({status})"));
    Err((status, message))
}

fn title(kind: &str) -> &'static str {
    match kind {
        "plan" => "Plan to approve",
        "question" => "Question",
        "secret" => "Needs a secret",
        _ => "Needs your permission",
    }
}

fn asker(ask: &AgentAsk) -> String {
    let who = match (&ask.task, &ask.task_title) {
        (Some(task), Some(title)) => format!("{task} {title}"),
        _ => "Coordinator".to_string(),
    };
    format!("{who} · {}", ask.space_name)
}

/// What the person has picked or typed for one question.
#[derive(Clone, Default)]
struct Draft {
    picked: Vec<usize>,
    typed: String,
}

impl Draft {
    fn is_empty(&self) -> bool {
        self.picked.is_empty() && self.typed.trim().is_empty()
    }

    fn body(&self) -> Value {
        if self.typed.trim().is_empty() {
            json!({ "picked": self.picked })
        } else {
            json!({ "typed": self.typed })
        }
    }
}

/// How long answer buttons stay off after the chat or its cards change. Anything that
/// can move a card under the pointer must not be answered by a click already on its way.
const SETTLE: std::time::Duration = std::time::Duration::from_millis(700);

/// True when a chat with no cards gets its first.
fn first_arrival(had: Option<bool>, has: bool) -> bool {
    has && had != Some(true)
}

/// False from each change until [`SETTLE`] passes with no further one.
fn settles(changed: impl Fn() + 'static) -> ReadSignal<bool> {
    let (settled, set_settled) = signal(false);
    let latest = StoredValue::new(0u64);
    Effect::new(move |_| {
        changed();
        latest.update_value(|n| *n += 1);
        let mine = latest.get_value();
        set_settled.set(false);
        set_timeout(
            move || {
                if latest.try_get_value() == Some(mine) {
                    set_settled.try_set(true);
                }
            },
            SETTLE,
        );
    });
    settled
}

/// Scrolls the open chat to its end, where the cards are.
fn show_newest() {
    if let Ok(Some(body)) = document().query_selector(".chatd__body") {
        body.set_scroll_top(body.scroll_height());
    }
}

/// The cards for one coordinator chat.
#[component]
pub fn AskList(
    #[prop(into)] coordinator: Signal<String>,
    /// Changes whenever the messages above the cards do.
    #[prop(into)]
    thread: Signal<()>,
) -> impl IntoView {
    let feed = AsksFeed::watch();
    let gone = RwSignal::new(None::<String>);
    let mine = move || {
        let key = coordinator.get();
        feed.data.with(|d| {
            d.asks
                .iter()
                .filter(|a| a.coordinator.as_ref() == Some(&key))
                .cloned()
                .collect::<Vec<_>>()
        })
    };
    let shown = Memo::new(move |_| mine().into_iter().map(|a| a.id).collect::<Vec<_>>());
    let settled = settles(move || {
        thread.get();
        shown.track();
        gone.track();
    });
    // A first card must not arrive below the visible part of the chat.
    Effect::new(move |had: Option<bool>| {
        let has = shown.with(|ids| !ids.is_empty());
        if first_arrival(had, has) {
            request_animation_frame(show_newest);
        }
        has
    });
    let in_terminal = move || {
        let key = coordinator.get();
        feed.data.with(|d| {
            d.waiting
                .iter()
                .any(|w| w.task.is_none() && w.coordinator.as_ref() == Some(&key))
        })
    };

    view! {
        {move || gone.get().map(|text| view! { <p class="jds-hint" role="status">{text}</p> })}
        <For each=mine key=|ask| ask.id.clone() let:ask>
            <AskCard ask=ask feed=feed gone=gone settled=settled />
        </For>
        <Show when=in_terminal>
            <p class="chatd-agent-notice" role="status">
                "Waiting in its terminal. Answer it in the Herdr window."
            </p>
        </Show>
    }
}

#[component]
fn AskCard(
    ask: AgentAsk,
    feed: AsksFeed,
    gone: RwSignal<Option<String>>,
    settled: ReadSignal<bool>,
) -> impl IntoView {
    let busy = RwSignal::new(false);
    let error = RwSignal::new(None::<String>);
    let note = RwSignal::new(String::new());
    let drafts = RwSignal::new(vec![Draft::default(); ask.questions.len()]);
    let id = StoredValue::new(ask.id.clone());

    let send = move |body: Value| {
        if busy.get_untracked() {
            return;
        }
        busy.set(true);
        error.set(None);
        gone.set(None);
        spawn_local(async move {
            match send_answer(&id.get_value(), body).await {
                Ok(()) => feed.refresh(),
                // The card is about to leave, so the list shows why.
                Err((409, message)) => {
                    gone.set(Some(message));
                    feed.refresh();
                }
                Err((status, message)) => {
                    let _ = error.try_set(Some(message));
                    let _ = busy.try_set(false);
                    if status == 504 {
                        feed.refresh();
                    }
                }
            }
        });
    };

    let approve_button = move |label: &'static str, decision: &'static str| {
        view! {
            <button type="button" class="jds-btn jds-btn--primary jds-btn--sm" data-action="approve-ask"
                disabled=move || busy.get() || !settled.get()
                on:click=move |_| send(json!({ "decision": decision }))>{label}</button>
        }
    };
    let error_line = move || {
        error
            .get()
            .map(|e| view! { <p class="jds-hint jds-hint--error" role="alert">{e}</p> })
    };

    let controls = match ask.kind.as_str() {
        _ if !ask.answerable => view! { <p class="jds-hint">{WINDOW_ONLY}</p> }.into_any(),
        "permission" => view! {
            {error_line}
            <div class="action-request-actions">
                {(!ask.cut).then(|| approve_button("Approve", "allow"))}
                <button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-action="reject-ask"
                    disabled=move || busy.get() || !settled.get()
                    on:click=move |_| send(json!({ "decision": "deny" }))>"Reject"</button>
            </div>
        }
        .into_any(),
        "plan" => {
            let note_id = format!("ask-note-{}", ask.id);
            view! {
                <Field>
                    <FormLabel control_id=note_id.clone()>"What should change"</FormLabel>
                    <textarea class="jds-textarea" id=note_id.clone() rows="3"
                        prop:value=move || note.get()
                        on:input=move |e| note.set(event_target_value(&e))></textarea>
                </Field>
                {error_line}
                <div class="action-request-actions">
                    {(!ask.cut).then(|| approve_button("Approve", "approve_plan"))}
                    <button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-action="keep-planning"
                        disabled=move || busy.get() || !settled.get() || note.with(|n| n.trim().is_empty())
                        on:click=move |_| send(json!({ "decision": "keep_planning", "note": note.get_untracked() }))>
                        "Keep planning"
                    </button>
                </div>
            }
            .into_any()
        }
        _ => {
            let several = ask.questions.len() > 1;
            let card = ask.id.clone();
            view! {
                {ask.questions.clone().into_iter().enumerate()
                    .map(|(at, question)| question_fields(&card, at, question, several, drafts))
                    .collect_view()}
                {error_line}
                <div class="action-request-actions">
                    <button type="button" class="jds-btn jds-btn--primary jds-btn--sm" data-action="send-answer"
                        disabled=move || busy.get() || !settled.get() || drafts.with(|d| d.iter().any(Draft::is_empty))
                        on:click=move |_| {
                            let answers: Vec<Value> = drafts.with_untracked(|d| d.iter().map(Draft::body).collect());
                            send(json!({ "decision": "answers", "answers": answers }));
                        }>
                        "Send answer"
                    </button>
                </div>
            }
            .into_any()
        }
    };

    view! {
        <div class="action-request-card" role="region" aria-label="Agent request" data-ask-id=ask.id.clone()>
            <div class="jds-card jds-card--pad-sm">
                <div class="action-request-stack">
                    <h2 class="action-request-title">{title(&ask.kind)}</h2>
                    <p class="action-request-target">{asker(&ask)}</p>
                    // Shown as written, so nothing in a command can be hidden by formatting.
                    <pre class="action-request-arguments">{visible(&ask.text)}</pre>
                    {(ask.cut && ask.answerable).then(|| view! {
                        <p class="jds-hint">"This is cut short here. To approve it, use the Herdr window."</p>
                    })}
                    {controls}
                </div>
            </div>
        </div>
    }
}

fn question_fields(
    card: &str,
    at: usize,
    question: Question,
    several: bool,
    drafts: RwSignal<Vec<Draft>>,
) -> impl IntoView {
    let name = format!("ask-{card}-{at}");
    let typed_id = format!("{name}-typed");
    let many = question.many;
    let notes = question.notes;
    let choices = question
        .choices
        .into_iter()
        .enumerate()
        .map(|(index, label)| {
            let label = visible(&label);
            let about = notes.get(index).and_then(ChoiceNote::line);
            let checked = move || drafts.with(|d| d.get(at).is_some_and(|x| x.picked.contains(&index)));
            let pick = move |_| {
                drafts.update(|d| {
                    let Some(draft) = d.get_mut(at) else { return };
                    draft.typed.clear();
                    if !many {
                        draft.picked = vec![index];
                    } else if let Some(found) = draft.picked.iter().position(|p| *p == index) {
                        draft.picked.remove(found);
                    } else {
                        draft.picked.push(index);
                    }
                });
            };
            if many {
                view! {
                    <label class="jds-check jds-checkbox">
                        <input type="checkbox" name=name.clone() prop:checked=checked on:change=pick />
                        <span class="jds-check__box" aria-hidden="true">
                            <Icon svg=icons::CHECK name="check" size=12 />
                        </span>
                        <span>
                            {label}
                            {about.map(|text| view! { <span class="jds-hint">" " {text}</span> })}
                        </span>
                    </label>
                }
                .into_any()
            } else {
                view! {
                    <label class="jds-radio-card">
                        <input type="radio" name=name.clone() prop:checked=checked on:change=pick />
                        <span class="jds-radio-card__label">{label}</span>
                        {about.map(|text| view! { <span class="jds-radio-card__description">{text}</span> })}
                    </label>
                }
                .into_any()
            }
        })
        .collect_view();

    view! {
        <div class="action-request-stack">
            {several.then(|| view! { <p class="action-request-target">{visible(&question.text)}</p> })}
            // One per row: the chat is too narrow for the shared three-column grid.
            <div class="action-request-stack" role="group" aria-label=question.text.clone()>{choices}</div>
            <Field>
                <FormLabel control_id=typed_id.clone()>"Or type your own answer"</FormLabel>
                <textarea class="jds-textarea" id=typed_id.clone() rows="2"
                    prop:value=move || drafts.with(|d| d.get(at).map(|x| x.typed.clone()).unwrap_or_default())
                    on:input=move |e| {
                        let text = event_target_value(&e);
                        drafts.update(|d| {
                            let Some(draft) = d.get_mut(at) else { return };
                            draft.picked.clear();
                            draft.typed = text;
                        });
                    }></textarea>
            </Field>
        </div>
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_first_card_scrolls_the_chat() {
        assert!(first_arrival(None, true));
        assert!(first_arrival(Some(false), true));
        assert!(!first_arrival(Some(true), true));
        assert!(!first_arrival(Some(true), false));
    }

    #[test]
    fn direction_marks_are_spelled_out() {
        assert_eq!(visible("rm a\u{202E}b"), "rm a[U+202E]b");
        assert_eq!(visible("echo caf\u{e9}"), "echo caf\u{e9}");
    }

    #[test]
    fn a_choice_says_what_it_does_and_whether_it_is_recommended() {
        let note = |description: &str, recommended| ChoiceNote {
            description: description.into(),
            recommended,
        };
        assert_eq!(note("", false).line(), None);
        assert_eq!(note("", true).line().as_deref(), Some("Recommended"));
        assert_eq!(
            note("Deletes it", true).line().as_deref(),
            Some("Recommended. Deletes it")
        );
    }

    #[test]
    fn a_typed_answer_is_sent_instead_of_picks() {
        let mut draft = Draft::default();
        assert!(draft.is_empty());
        draft.picked = vec![1];
        assert_eq!(draft.body(), json!({ "picked": [1] }));
        draft.typed = "Later".into();
        assert_eq!(draft.body(), json!({ "typed": "Later" }));
    }
}
