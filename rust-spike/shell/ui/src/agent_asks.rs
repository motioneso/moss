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
    pub many: bool,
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

/// The cards for one coordinator chat.
#[component]
pub fn AskList(#[prop(into)] coordinator: Signal<String>) -> impl IntoView {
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
            <AskCard ask=ask feed=feed gone=gone />
        </For>
        <Show when=in_terminal>
            <p class="chatd-agent-notice" role="status">
                "Waiting in its terminal. Answer it in the Herdr window."
            </p>
        </Show>
    }
}

#[component]
fn AskCard(ask: AgentAsk, feed: AsksFeed, gone: RwSignal<Option<String>>) -> impl IntoView {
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
                disabled=move || busy.get()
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
                    disabled=move || busy.get()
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
                        disabled=move || busy.get() || note.with(|n| n.trim().is_empty())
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
                        disabled=move || busy.get() || drafts.with(|d| d.iter().any(Draft::is_empty))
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
                    <pre class="action-request-arguments">{ask.text.clone()}</pre>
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
    let choices = question
        .choices
        .into_iter()
        .enumerate()
        .map(|(index, label)| {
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
                        <span>{label}</span>
                    </label>
                }
                .into_any()
            } else {
                view! {
                    <label class="jds-radio-card">
                        <input type="radio" name=name.clone() prop:checked=checked on:change=pick />
                        <span class="jds-radio-card__label">{label}</span>
                    </label>
                }
                .into_any()
            }
        })
        .collect_view();

    view! {
        <div class="action-request-stack">
            {several.then(|| view! { <p class="action-request-target">{question.text.clone()}</p> })}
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
    fn a_typed_answer_is_sent_instead_of_picks() {
        let mut draft = Draft::default();
        assert!(draft.is_empty());
        draft.picked = vec![1];
        assert_eq!(draft.body(), json!({ "picked": [1] }));
        draft.typed = "Later".into();
        assert_eq!(draft.body(), json!({ "typed": "Later" }));
    }
}
