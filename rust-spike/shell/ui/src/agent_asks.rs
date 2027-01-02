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

/// False from each change until [`SETTLE`] passes with no further one. Coming back to the
/// window counts as a change, because the chat may have moved while it was away.
fn settles(changed: impl Fn() + 'static) -> ReadSignal<bool> {
    let (settled, set_settled) = signal(false);
    let latest = StoredValue::new(0u64);
    let returned = RwSignal::new(0u64);
    let again = move || returned.update(|n| *n += 1);
    let focus = window_event_listener(leptos::ev::focus, move |_| again());
    let visibility = window_event_listener(leptos::ev::visibilitychange, move |_| again());
    on_cleanup(move || {
        focus.remove();
        visibility.remove();
    });
    Effect::new(move |_| {
        changed();
        returned.track();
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

/// Room a request's first line of text takes, with its padding.
const FIRST_LINE_PX: f64 = 32.0;

/// Whether a card can be read from its start. Both tops are measured from the top of the view.
fn opening_shown(card_top: f64, text_top: f64, view_height: f64) -> bool {
    card_top >= -1.0 && text_top + FIRST_LINE_PX <= view_height + 1.0
}

/// Whether the person can be looking at the page.
fn window_in_use() -> bool {
    let page = document();
    !page.hidden() && page.has_focus().unwrap_or(false)
}

fn opening_on_screen(card: &web_sys::Element) -> bool {
    let body = card.closest(".chatd__body").ok().flatten();
    let text = card.query_selector("pre").ok().flatten();
    let (Some(body), Some(text)) = (body, text) else {
        return false;
    };
    let view_top = body.get_bounding_client_rect().top();
    let line = text.get_bounding_client_rect();
    if !opening_shown(
        card.get_bounding_client_rect().top() - view_top,
        line.top() - view_top,
        f64::from(body.client_height()),
    ) {
        return false;
    }
    // Something drawn over the first line, such as a list or dialog, hides it.
    let on_top = document().element_from_point(line.left() as f32 + 8.0, line.top() as f32 + 8.0);
    card.contains(on_top.as_ref().map(AsRef::<web_sys::Node>::as_ref))
}

/// Runs once the current layout has been painted, after any scroll still waiting for a frame.
fn after_paint(run: impl FnOnce() + 'static) {
    request_animation_frame(move || request_animation_frame(run));
}

/// The cards for one coordinator chat.
#[component]
pub fn AskList(
    #[prop(into)] coordinator: Signal<String>,
    /// Changes whenever the messages above the cards do.
    #[prop(into)]
    thread: Signal<()>,
    /// Reports the ids of the cards on screen, so the chat can decide where to scroll.
    cards: RwSignal<Vec<String>>,
    /// Changes whenever the chat scrolls.
    #[prop(into)]
    scrolled: Signal<()>,
    /// True while a list lies over the chat.
    #[prop(into)]
    covered: Signal<bool>,
    /// True when this browser is approved (Talk) and can answer requests.
    #[prop(into)]
    can_answer: Signal<bool>,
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
    // A hint or an error line changes a card's height, which moves the buttons under it.
    let resized = RwSignal::new(0u32);
    let settled = settles(move || {
        thread.get();
        shown.track();
        gone.track();
        resized.track();
        covered.track();
    });
    Effect::new(move |_| cards.set(shown.get()));
    on_cleanup(move || {
        cards.try_set(Vec::new());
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
            <AskCard ask=ask feed=feed gone=gone resized=resized settled=settled scrolled=scrolled covered=covered can_answer=can_answer />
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
    resized: RwSignal<u32>,
    settled: ReadSignal<bool>,
    scrolled: Signal<()>,
    covered: Signal<bool>,
    can_answer: Signal<bool>,
) -> impl IntoView {
    // Approving or answering waits until the request has been readable from its start.
    let seen = RwSignal::new(false);
    let unread = RwSignal::new(false);
    let card = NodeRef::<leptos::html::Div>::new();
    Effect::new(move |_| {
        scrolled.track();
        if !settled.get() || seen.get_untracked() {
            return;
        }
        after_paint(move || {
            // Returning to the window or closing the list restarts the pause, which runs this again.
            let node = card.try_get_untracked().flatten();
            let Some(node) = node.filter(|_| window_in_use() && !covered.get_untracked()) else {
                return;
            };
            let shown = opening_on_screen(&node);
            seen.try_set(shown);
            if unread.try_get_untracked() != Some(!shown) {
                unread.try_set(!shown);
                resized.try_update(|n| *n += 1);
            }
        });
    });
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
        if error.get_untracked().is_some() {
            error.set(None);
            resized.update(|n| *n += 1);
        }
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
                    resized.try_update(|n| *n += 1);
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
                disabled=move || busy.get() || !settled.get() || !seen.get()
                on:click=move |_| send(json!({ "decision": decision }))>{label}</button>
        }
    };
    let read_first = move || {
        unread.get().then(|| {
            view! { <p class="jds-hint" role="status">"Scroll up and read this from the start first."</p> }
        })
    };
    let error_line = move || {
        error
            .get()
            .map(|e| view! { <p class="jds-hint jds-hint--error" role="alert">{e}</p> })
    };

    let ask_kind = ask.kind.clone();
    let ask_answerable = ask.answerable;
    let ask_cut = ask.cut;
    let ask_id_for_controls = ask.id.clone();
    let ask_questions = ask.questions.clone();
    let render_controls = move || {
        if !can_answer.get() {
            return view! { <p class="jds-hint" data-ask-look-only="true">"Answer from an approved device."</p> }.into_any();
        }
        match ask_kind.as_str() {
            _ if !ask_answerable => view! { <p class="jds-hint">{WINDOW_ONLY}</p> }.into_any(),
            "permission" => view! {
                {error_line}
                {(!ask_cut).then_some(read_first)}
                <div class="action-request-actions">
                    {(!ask_cut).then(|| approve_button("Approve", "allow"))}
                    <button type="button" class="jds-btn jds-btn--quiet jds-btn--sm" data-action="reject-ask"
                        disabled=move || busy.get() || !settled.get()
                        on:click=move |_| send(json!({ "decision": "deny" }))>"Reject"</button>
                </div>
            }
            .into_any(),
            "plan" => {
                let note_id = format!("ask-note-{ask_id_for_controls}");
                view! {
                    <Field>
                        <FormLabel control_id=note_id.clone()>"What should change"</FormLabel>
                        <textarea class="jds-textarea" id=note_id.clone() rows="3"
                            prop:value=move || note.get()
                            on:input=move |e| note.set(event_target_value(&e))></textarea>
                    </Field>
                    {error_line}
                    {(!ask_cut).then_some(read_first)}
                    <div class="action-request-actions">
                        {(!ask_cut).then(|| approve_button("Approve", "approve_plan"))}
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
                let several = ask_questions.len() > 1;
                let asked = ask_id_for_controls.clone();
                view! {
                    {ask_questions.clone().into_iter().enumerate()
                        .map(|(at, question)| question_fields(&asked, at, question, several, drafts))
                        .collect_view()}
                    {error_line}
                    {read_first}
                    <div class="action-request-actions">
                        <button type="button" class="jds-btn jds-btn--primary jds-btn--sm" data-action="send-answer"
                            disabled=move || busy.get() || !settled.get() || !seen.get() || drafts.with(|d| d.iter().any(Draft::is_empty))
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
        }
    };

    view! {
        <div class="action-request-card" role="region" aria-label="Agent request" data-ask-id=ask.id.clone()
            node_ref=card>
            <div class="jds-card jds-card--pad-sm">
                <div class="action-request-stack">
                    <h2 class="action-request-title">{title(&ask.kind)}</h2>
                    <p class="action-request-target">{asker(&ask)}</p>
                    // Shown as written, so nothing in a command can be hidden by formatting.
                    <pre class="action-request-arguments">{visible(&ask.text)}</pre>
                    {(ask.cut && ask.answerable).then(|| view! {
                        <p class="jds-hint">"This is cut short here. To approve it, use the Herdr window."</p>
                    })}
                    {render_controls}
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
    fn a_request_counts_as_read_only_from_its_start() {
        assert!(opening_shown(0.0, 80.0, 368.0));
        assert!(opening_shown(150.0, 230.0, 368.0));
        // Its top has moved above the view.
        assert!(!opening_shown(-36.0, 44.0, 368.0));
        assert!(!opening_shown(-2162.0, -2082.0, 368.0));
        // Only the heading peeks in at the bottom.
        assert!(!opening_shown(300.0, 380.0, 368.0));
        // The chat is not laid out.
        assert!(!opening_shown(0.0, 0.0, 0.0));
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
