//! Artifact and proof viewer at `/agents/space/<space>/artifacts/<id>` (Daily work Phase 4).
//!
//! A recipe is drawn from typed data. Its text reaches the page only as text nodes, its links only
//! through the safe Markdown renderer, and its pictures only through Moss's own route.

use gloo_net::http::Request;
use leptos::ev;
use leptos::prelude::*;
use leptos::task::spawn_local;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::agents_drawer::{task_status_meta, ActiveAgentChat};
use crate::agents_pages::{
    can_accept_task, can_send_back_task, decode_segment, format_timestamp, is_talk,
    AgentArtifactInfo, AgentLinkInfo, AgentOverviewInfo, AgentTaskInfo, AgentWriteError,
};
use crate::agents_send_back::SendBackDialog;
use crate::agents_task_controls::{delete_artifact, DeleteOutcome};
use crate::chat_md::Markdown;
use crate::frame::{Icon, Navigate, OpenAgentChat};
use crate::{api, icons};
use moss_module_ui::{Dialog, IconButton};

const NO_RECIPE: &str = "Open this one in the Herdr window.";
const UNKNOWN_BLOCK: &str = "Can't show this part";
const TONES: [&str; 4] = [
    "jds-chart__tone--1",
    "jds-chart__tone--2",
    "jds-chart__tone--ink",
    "jds-chart__tone--accent",
];
const PIE_COLORS: [&str; 4] = [
    "var(--steel)",
    "var(--gold-strong)",
    "var(--text)",
    "var(--accent-meter)",
];

#[derive(Deserialize, Clone, PartialEq, Debug)]
pub struct Column {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub align: Option<String>,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
pub struct Series {
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub values: Vec<f64>,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
pub struct Stat {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub note: Option<String>,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
pub struct Picture {
    pub src: String,
    #[serde(default)]
    pub caption: Option<String>,
    #[serde(default)]
    pub width: Option<u32>,
    #[serde(default)]
    pub height: Option<u32>,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
pub struct Tab {
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub blocks: Vec<Block>,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
pub struct ChoiceOption {
    pub label: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
pub struct FormField {
    pub name: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Deserialize, Clone, PartialEq, Debug)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Block {
    Heading {
        text: String,
        #[serde(default)]
        level: u8,
    },
    Text {
        md: String,
    },
    List {
        #[serde(default)]
        items: Vec<String>,
        #[serde(default)]
        ordered: bool,
    },
    Table {
        #[serde(default)]
        columns: Vec<Column>,
        #[serde(default)]
        rows: Vec<Vec<String>>,
    },
    Chart {
        kind: String,
        #[serde(default)]
        labels: Vec<String>,
        #[serde(default)]
        series: Vec<Series>,
    },
    Stats {
        #[serde(default)]
        items: Vec<Stat>,
    },
    Image {
        image: Picture,
    },
    Pair {
        before: Picture,
        after: Picture,
    },
    Code {
        text: String,
        #[serde(default)]
        lang: Option<String>,
    },
    Callout {
        #[serde(default)]
        tone: String,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        md: Option<String>,
    },
    Columns {
        #[serde(default)]
        columns: Vec<Vec<Block>>,
    },
    Tabs {
        #[serde(default)]
        tabs: Vec<Tab>,
    },
    Details {
        #[serde(default)]
        summary: String,
        #[serde(default)]
        blocks: Vec<Block>,
    },
    Divider,
    Choice {
        #[serde(default)]
        id: Option<String>,
        question: String,
        #[serde(default)]
        options: Vec<ChoiceOption>,
    },
    Form {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        fields: Vec<FormField>,
        #[serde(default)]
        submit: Option<String>,
    },
    Button {
        #[serde(default)]
        id: Option<String>,
        label: String,
        reply: String,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Deserialize, Clone, PartialEq)]
struct ArtifactPage {
    #[serde(default)]
    blocks: Option<Vec<Block>>,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct ProofRef {
    pub id: String,
    #[serde(default)]
    pub space: Option<String>,
    #[serde(default)]
    pub version: Option<u32>,
}

#[derive(Deserialize, Clone, PartialEq)]
pub struct Evidence {
    #[serde(default)]
    pub proof: Option<ProofRef>,
}

pub fn artifact_delete_prompt(title: &str, version: u32) -> String {
    let versions = version.max(1);
    if versions == 1 {
        format!("Delete \"{title}\" (1 version)? This removes it from Herdr and cannot be undone.")
    } else {
        format!(
            "Delete \"{title}\" ({versions} versions)? This removes all {versions} versions from Herdr and cannot be undone."
        )
    }
}

#[component]
pub fn DeleteArtifactDialog(
    artifact: AgentArtifactInfo,
    busy: RwSignal<bool>,
    uncertain: Signal<bool>,
    error: RwSignal<Option<String>>,
    on_confirm: Callback<()>,
    on_close: Callback<()>,
) -> impl IntoView {
    let locked = move || busy.get() || uncertain.get();
    let prompt = artifact_delete_prompt(&artifact.title, artifact.version);
    view! {
        <Dialog
            title="Delete artifact"
            on_close=Callback::new(move |_| {
                if !busy.get_untracked() {
                    on_close.run(());
                }
            })
        >
            <div class="jds-dialog__head" data-artifact-delete-confirm=artifact.id.clone()>
                <div class="jds-dialog__heading">
                    <h2 class="jds-dialog__title">"Delete artifact"</h2>
                    <IconButton
                        aria_label="Close delete confirmation"
                        on_click=Callback::new(move |_| {
                            if !busy.get_untracked() {
                                on_close.run(());
                            }
                        })
                    >
                        <Icon svg=icons::X name="x" size=18 />
                    </IconButton>
                </div>
            </div>
            <div class="jds-dialog__body">
                <p>{prompt}</p>
                {move || error.get().map(|msg| view! {
                    <p class="jds-hint jds-hint--error" role="alert">{msg}</p>
                })}
            </div>
            <div class="jds-dialog__foot">
                <button
                    type="button"
                    class="jds-btn jds-btn--quiet"
                    data-action="cancel-delete-artifact"
                    disabled=move || busy.get()
                    on:click=move |_| on_close.run(())
                >
                    "Cancel"
                </button>
                <button
                    type="button"
                    class="jds-btn jds-btn--danger"
                    data-action="confirm-delete-artifact"
                    disabled=locked
                    on:click=move |_| on_confirm.run(())
                >
                    "Delete artifact"
                </button>
            </div>
        </Dialog>
    }
}

/// Where the board's Proof button goes, or what it says when it can't go there.
///
/// A proof with no version is named by its task but not yet in the artifact list.
pub fn proof_destination(task_ref: &str, evidence: Evidence) -> Result<String, String> {
    match evidence.proof {
        Some(proof) if proof.version.is_some() => match proof.space.as_deref() {
            Some(space) if !space.is_empty() => {
                Ok(artifact_page_path(space, &proof.id, Some(task_ref)))
            }
            _ => Err(format!(
                "The proof for {task_ref} is outside every open space, so it can't be opened here."
            )),
        },
        Some(_) => Err(format!(
            "The proof for {task_ref} can't be opened yet. Try again in a moment."
        )),
        None => Err(format!("{task_ref} has no proof.")),
    }
}

/// Extracts the space and artifact ids from `/agents/space/<space>/artifacts/<id>`.
pub fn parse_artifact_path(path: &str) -> Option<(String, String)> {
    let rest = path.strip_prefix("/agents/space/")?;
    let rest = rest.split('?').next().unwrap_or_default();
    let mut parts = rest.trim_end_matches('/').split('/');
    let (space, marker, id) = (parts.next()?, parts.next()?, parts.next()?);
    if space.is_empty() || marker != "artifacts" || id.is_empty() || parts.next().is_some() {
        return None;
    }
    Some((decode_segment(space), decode_segment(id)))
}

/// Percent-encodes everything outside the unreserved set, so a value stays one path segment.
pub fn encode_component(raw: &str) -> String {
    raw.bytes()
        .map(|b| {
            if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
                char::from(b).to_string()
            } else {
                format!("%{b:02X}")
            }
        })
        .collect()
}

/// The viewer's address. `task` asks the page to show that task beside the proof.
pub fn artifact_page_path(space: &str, id: &str, task: Option<&str>) -> String {
    let base = format!(
        "/agents/space/{}/artifacts/{}",
        encode_component(space),
        encode_component(id)
    );
    match task {
        Some(t) => format!("{base}?task={}", encode_component(t)),
        None => base,
    }
}

fn picture_url(id: &str, version: u32, src: &str) -> String {
    format!(
        "/api/agents/artifacts/{}/versions/{version}/files/{}",
        encode_component(id),
        encode_component(src)
    )
}

pub async fn fetch_evidence(task_ref: &str) -> Result<Evidence, String> {
    let url = format!("/api/agents/tasks/{}/evidence", encode_component(task_ref));
    api::get_json::<Evidence>(&url).await
}

async fn send_artifact_reply(
    id: &str,
    version: u32,
    text: &str,
    block: Option<&str>,
) -> Result<(), AgentWriteError> {
    let url = format!(
        "/api/agents/artifacts/{}/versions/{version}/reply",
        encode_component(id)
    );
    let response = Request::post(&url)
        .json(&json!({ "text": text, "block": block }))
        .map_err(|e| AgentWriteError {
            message: api::unreachable(e),
            uncertain: false,
            approval_required: false,
        })?
        .send()
        .await
        .map_err(|_| AgentWriteError {
            message: "Could not reach Moss. Check before you try again.".to_string(),
            uncertain: true,
            approval_required: false,
        })?;
    let status = response.status();
    if !(200..=299).contains(&status) {
        let body = response.json::<Value>().await.unwrap_or(Value::Null);
        let approval_required =
            status == 403 && body["code"].as_str() == Some("device_approval_required");
        let message = body["error"]
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| format!("Reply failed ({status})"));
        return Err(AgentWriteError {
            message,
            uncertain: status == 504,
            approval_required,
        });
    }
    Ok(())
}

pub fn choice_reply(question: &str, label: &str) -> String {
    format!("{question}: {label}")
}

/// One line per field under the form's title, in the order the form shows them.
pub fn form_reply(
    title: Option<&str>,
    submit: Option<&str>,
    fields: &[FormField],
    values: &[String],
) -> String {
    let mut out = title.or(submit).unwrap_or("Form").to_string();
    for (i, field) in fields.iter().enumerate() {
        let raw = values.get(i).map(|v| v.trim()).unwrap_or_default();
        let value = match (field.kind.as_str(), raw) {
            ("checkbox", "yes") => "yes",
            ("checkbox", _) => "no",
            (_, "") => "(empty)",
            (_, other) => other,
        };
        let label = field.label.as_deref().unwrap_or(&field.name);
        out.push_str(&format!("\n{label}: {value}"));
    }
    out
}

/// What the recipe blocks need in order to load pictures and send replies.
#[derive(Clone)]
pub struct RecipeCtx {
    pub id: String,
    pub version: u32,
    pub can_write: bool,
    pub on_refresh: Callback<()>,
}

#[derive(Clone, PartialEq)]
enum ReplyState {
    Idle,
    Sending,
    Sent,
    Unknown(String),
    Failed(String),
}

impl ReplyState {
    /// A sent or uncertain reply is never offered again.
    fn locked(&self) -> bool {
        matches!(self, Self::Sending | Self::Sent | Self::Unknown(_))
    }
}

fn send_reply(ctx: &RecipeCtx, block: Option<String>, text: String, state: RwSignal<ReplyState>) {
    if state.with_untracked(ReplyState::locked) {
        return;
    }
    state.set(ReplyState::Sending);
    let (id, version, on_refresh) = (ctx.id.clone(), ctx.version, ctx.on_refresh);
    spawn_local(async move {
        let next = match send_artifact_reply(&id, version, &text, block.as_deref()).await {
            Ok(()) => ReplyState::Sent,
            Err(err) if err.uncertain => {
                on_refresh.run(());
                ReplyState::Unknown(err.message)
            }
            Err(err) => ReplyState::Failed(err.message),
        };
        let _ = state.try_set(next);
    });
}

fn reply_status(state: RwSignal<ReplyState>) -> impl IntoView {
    move || match state.get() {
        ReplyState::Sent => view! {
            <p class="jds-hint" role="status">"Sent"</p>
        }
        .into_any(),
        ReplyState::Unknown(msg) | ReplyState::Failed(msg) => view! {
            <p class="jds-hint jds-hint--error" role="alert">{msg}</p>
        }
        .into_any(),
        _ => ().into_any(),
    }
}

pub fn render_blocks(blocks: Vec<Block>, ctx: &RecipeCtx) -> AnyView {
    blocks
        .into_iter()
        .map(|block| render_block(block, ctx))
        .collect_view()
        .into_any()
}

fn prose(md: String) -> AnyView {
    view! { <div class="jds-prose"><Markdown text=md /></div> }.into_any()
}

fn render_block(block: Block, ctx: &RecipeCtx) -> AnyView {
    match block {
        Block::Heading { text, level } => match level {
            0..=2 => view! { <h2 class="agents-art__h2">{text}</h2> }.into_any(),
            3 => view! { <h3 class="agents-art__h3">{text}</h3> }.into_any(),
            _ => view! { <h4 class="agents-art__h4">{text}</h4> }.into_any(),
        },
        Block::Text { md } => prose(md),
        Block::List { items, ordered } => {
            let rows = items
                .into_iter()
                .map(|item| view! { <li>{item}</li> })
                .collect_view();
            if ordered {
                view! { <div class="jds-prose"><ol>{rows}</ol></div> }.into_any()
            } else {
                view! { <div class="jds-prose"><ul>{rows}</ul></div> }.into_any()
            }
        }
        Block::Table { columns, rows } => render_table(columns, rows),
        Block::Chart {
            kind,
            labels,
            series,
        } => render_chart(&kind, labels, series),
        Block::Stats { items } => view! {
            <dl class="agents-art__stats">
                {items.into_iter().map(|s| view! {
                    <div class="agents-art__stat">
                        <dt class="jds-eyebrow jds-eyebrow--muted">{s.label}</dt>
                        <dd class="agents-art__stat-value">{s.value}</dd>
                        {s.note.map(|n| view! { <dd class="agents-art__caption">{n}</dd> })}
                    </div>
                }).collect_view()}
            </dl>
        }
        .into_any(),
        Block::Image { image } => render_picture(image, None, ctx),
        Block::Pair { before, after } => view! {
            <div class="agents-art__pair">
                {render_picture(before, Some("Before"), ctx)}
                {render_picture(after, Some("After"), ctx)}
            </div>
        }
        .into_any(),
        Block::Code { text, lang } => view! {
            <pre class="agents-art__code" data-lang=lang><code>{text}</code></pre>
        }
        .into_any(),
        Block::Callout { tone, title, md } => {
            let eyebrow = match tone.as_str() {
                "good" => "Good",
                "warn" => "Watch out",
                "bad" => "Problem",
                _ => "Note",
            };
            view! {
                <div class="jds-note jds-note--practical" data-tone=tone>
                    <p class="jds-eyebrow jds-eyebrow--accent">{eyebrow}</p>
                    {title.map(|t| view! { <p class="agents-art__callout-title">{t}</p> })}
                    {md.map(prose)}
                </div>
            }
            .into_any()
        }
        Block::Columns { columns } => view! {
            <div class="agents-art__columns">
                {columns.into_iter().map(|blocks| view! {
                    <div class="agents-art__stack">{render_blocks(blocks, ctx)}</div>
                }).collect_view()}
            </div>
        }
        .into_any(),
        Block::Tabs { tabs } => render_tabs(tabs, ctx),
        Block::Details { summary, blocks } => view! {
            <details class="agents-art__details">
                <summary>{summary}</summary>
                <div class="agents-art__stack">{render_blocks(blocks, ctx)}</div>
            </details>
        }
        .into_any(),
        Block::Divider => view! { <hr class="jds-divider" /> }.into_any(),
        Block::Choice {
            id,
            question,
            options,
        } => render_choice(id, question, options, ctx.clone()),
        Block::Form {
            id,
            title,
            fields,
            submit,
        } => render_form(id, title, fields, submit, ctx.clone()),
        Block::Button { id, label, reply } => {
            if !ctx.can_write {
                return view! {
                    <div class="agents-art__reply">
                        <p class="jds-hint">"Approve this device to reply."</p>
                    </div>
                }
                .into_any();
            }
            let state = RwSignal::new(ReplyState::Idle);
            let ctx = ctx.clone();
            view! {
                <div class="agents-art__reply">
                    <button
                        type="button"
                        class="jds-btn jds-btn--secondary"
                        data-action="recipe-button"
                        disabled=move || state.with(ReplyState::locked)
                        on:click=move |_| send_reply(&ctx, id.clone(), reply.clone(), state)
                    >
                        {label}
                    </button>
                    {reply_status(state)}
                </div>
            }
            .into_any()
        }
        Block::Unknown => view! {
            <p class="agents-art__caption">{UNKNOWN_BLOCK}</p>
        }
        .into_any(),
    }
}

fn render_table(columns: Vec<Column>, rows: Vec<Vec<String>>) -> AnyView {
    let aligns: Vec<Option<String>> = columns.iter().map(|c| c.align.clone()).collect();
    let cell_class = move |i: usize| match aligns.get(i).and_then(|a| a.as_deref()) {
        Some("right") => "jds-table__num",
        Some("center") => "agents-art__center",
        _ => "",
    };
    view! {
        <div class="agents-art__scroll">
            <table class="jds-table">
                <thead>
                    <tr>
                        {columns.into_iter().enumerate().map(|(i, c)| view! {
                            <th scope="col" class=cell_class(i)>{c.label}</th>
                        }).collect_view()}
                    </tr>
                </thead>
                <tbody>
                    {rows.into_iter().map(|row| view! {
                        <tr>
                            {row.into_iter().enumerate().map(|(i, cell)| view! {
                                <td class=cell_class(i)>{cell}</td>
                            }).collect_view()}
                        </tr>
                    }).collect_view()}
                </tbody>
            </table>
        </div>
    }
    .into_any()
}

fn value_text(v: f64) -> String {
    if v.fract() == 0.0 {
        format!("{v:.0}")
    } else {
        format!("{v}")
    }
}

/// Bar and line charts share one plot scaled from zero. Every number is also listed as text.
fn render_chart(kind: &str, labels: Vec<String>, series: Vec<Series>) -> AnyView {
    let values: Vec<Vec<f64>> = series
        .iter()
        .map(|s| {
            (0..labels.len())
                .map(|i| s.values.get(i).copied().unwrap_or(0.0))
                .map(|v| if v.is_finite() { v.max(0.0) } else { 0.0 })
                .collect()
        })
        .collect();
    let numbers = view! {
        <ul class="agents-art__numbers">
            {labels.iter().enumerate().map(|(i, label)| {
                let line = series
                    .iter()
                    .zip(&values)
                    .map(|(s, v)| match &s.name {
                        Some(name) => format!("{name} {}", value_text(v[i])),
                        None => value_text(v[i]),
                    })
                    .collect::<Vec<_>>()
                    .join(", ");
                view! { <li><strong>{label.clone()}</strong>" "{line}</li> }
            }).collect_view()}
        </ul>
    };

    if kind == "pie" {
        let slices = values.first().cloned().unwrap_or_default();
        let total: f64 = slices.iter().sum();
        let mut at = 0.0;
        let stops: Vec<String> = slices
            .iter()
            .enumerate()
            .map(|(i, v)| {
                let from = at;
                at += if total > 0.0 { v / total * 100.0 } else { 0.0 };
                format!("{} {from:.3}% {at:.3}%", PIE_COLORS[i % PIE_COLORS.len()])
            })
            .collect();
        let background = format!("conic-gradient({})", stops.join(", "));
        return view! {
            <figure class="jds-chart" data-chart="pie">
                <div class="agents-art__pie" style:background=background aria-hidden="true"></div>
                <ul class="jds-chart__legend">
                    {labels.iter().enumerate().map(|(i, label)| view! {
                        <li class="jds-chart__legend-item">
                            <span class=format!("jds-chart__swatch {}", TONES[i % TONES.len()])></span>
                            {label.clone()}
                        </li>
                    }).collect_view()}
                </ul>
                {numbers}
            </figure>
        }
        .into_any();
    }

    let max = values
        .iter()
        .flatten()
        .copied()
        .fold(0.0_f64, f64::max)
        .max(f64::MIN_POSITIVE);
    let count = labels.len().max(1);
    let columns = format!("repeat({count}, minmax(0, 1fr))");
    let is_line = kind == "line";
    let legend = series
        .iter()
        .enumerate()
        .filter_map(|(i, s)| {
            s.name.clone().map(|name| {
                view! {
                    <li class="jds-chart__legend-item">
                        <span class=format!("jds-chart__swatch {}", TONES[i % TONES.len()])></span>
                        {name}
                    </li>
                }
            })
        })
        .collect_view();
    let plot = if is_line {
        view! {
            <svg class="jds-chart__svg" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
                {values.iter().enumerate().map(|(s, row)| {
                    let points = row
                        .iter()
                        .enumerate()
                        .map(|(i, v)| {
                            let x = (i as f64 + 0.5) / count as f64 * 100.0;
                            let y = 100.0 - v / max * 100.0;
                            format!("{x:.3},{y:.3}")
                        })
                        .collect::<Vec<_>>()
                        .join(" ");
                    view! {
                        <polyline
                            class=format!("jds-chart__line {}", TONES[s % TONES.len()])
                            vector-effect="non-scaling-stroke"
                            points=points
                        />
                    }
                }).collect_view()}
            </svg>
        }
        .into_any()
    } else {
        view! {
            <div class="jds-chart__cols" style:grid-template-columns=columns.clone()>
                {(0..labels.len()).map(|i| view! {
                    <div class="jds-chart__col">
                        {values.iter().enumerate().map(|(s, row)| {
                            let height = format!("{:.3}%", row[i] / max * 100.0);
                            view! {
                                <span class="jds-chart__slot">
                                    <span
                                        class=format!("jds-chart__bar {}", TONES[s % TONES.len()])
                                        style:bottom="0"
                                        style:height=height
                                    ></span>
                                </span>
                            }
                        }).collect_view()}
                    </div>
                }).collect_view()}
            </div>
        }
        .into_any()
    };
    view! {
        <figure class="jds-chart" data-chart=if is_line { "line" } else { "bar" }>
            <ul class="jds-chart__legend">{legend}</ul>
            <div class="agents-art__frame">
                <div class="jds-chart__plot" aria-hidden="true">{plot}</div>
                <div class="jds-chart__x" style:grid-template-columns=columns aria-hidden="true">
                    {labels.iter().map(|l| view! { <span>{l.clone()}</span> }).collect_view()}
                </div>
            </div>
            {numbers}
        </figure>
    }
    .into_any()
}

fn render_picture(picture: Picture, side: Option<&'static str>, ctx: &RecipeCtx) -> AnyView {
    let src = picture_url(&ctx.id, ctx.version, &picture.src);
    let alt = picture
        .caption
        .clone()
        .or_else(|| side.map(str::to_string))
        .unwrap_or_else(|| "Picture".to_string());
    let caption = match (side, picture.caption) {
        (Some(s), Some(c)) => Some(format!("{s} · {c}")),
        (Some(s), None) => Some(s.to_string()),
        (None, c) => c,
    };
    view! {
        <figure class="agents-art__figure">
            <img
                class="agents-art__img"
                src=src
                alt=alt
                width=picture.width
                height=picture.height
                loading="lazy"
            />
            {caption.map(|c| view! { <figcaption class="agents-art__caption">{c}</figcaption> })}
        </figure>
    }
    .into_any()
}

fn render_tabs(tabs: Vec<Tab>, ctx: &RecipeCtx) -> AnyView {
    let selected = RwSignal::new(0usize);
    let heads: Vec<String> = tabs.iter().map(|t| t.label.clone()).collect();
    view! {
        <div class="jds-tabs__root">
            <div class="jds-tabs__list" role="tablist">
                {heads.into_iter().enumerate().map(|(i, label)| view! {
                    <button
                        type="button"
                        role="tab"
                        class="jds-tabs__tab"
                        aria-selected=move || if selected.get() == i { "true" } else { "false" }
                        on:click=move |_| selected.set(i)
                    >
                        {label}
                    </button>
                }).collect_view()}
            </div>
            // Every panel is drawn once, so a half-filled form survives a tab change.
            {tabs.into_iter().enumerate().map(|(i, tab)| view! {
                <div class="jds-tabs__panel" role="tabpanel" hidden=move || selected.get() != i>
                    <div class="agents-art__stack">{render_blocks(tab.blocks, ctx)}</div>
                </div>
            }).collect_view()}
        </div>
    }
    .into_any()
}

fn render_choice(
    id: Option<String>,
    question: String,
    options: Vec<ChoiceOption>,
    ctx: RecipeCtx,
) -> AnyView {
    if !ctx.can_write {
        return view! {
            <div class="agents-art__reply" data-recipe-choice="true">
                <p class="agents-art__question">{question}</p>
                <p class="jds-hint">"Approve this device to reply."</p>
            </div>
        }
        .into_any();
    }
    let state = RwSignal::new(ReplyState::Idle);
    let heading = question.clone();
    view! {
        <div class="agents-art__reply" data-recipe-choice="true">
            <p class="agents-art__question">{heading}</p>
            <div class="agents-art__choices">
                {options.into_iter().map(|option| {
                    let text = choice_reply(&question, &option.label);
                    let ctx = ctx.clone();
                    let id = id.clone();
                    view! {
                        <div class="agents-art__choice">
                            <button
                                type="button"
                                class="jds-btn jds-btn--secondary"
                                data-action="recipe-choice"
                                disabled=move || state.with(ReplyState::locked)
                                on:click=move |_| send_reply(&ctx, id.clone(), text.clone(), state)
                            >
                                {option.label}
                            </button>
                            {option.description.map(|d| view! {
                                <span class="agents-art__caption">{d}</span>
                            })}
                        </div>
                    }
                }).collect_view()}
            </div>
            {reply_status(state)}
        </div>
    }
    .into_any()
}

fn render_form(
    id: Option<String>,
    title: Option<String>,
    fields: Vec<FormField>,
    submit: Option<String>,
    ctx: RecipeCtx,
) -> AnyView {
    if !ctx.can_write {
        return view! {
            <div class="agents-art__reply" data-recipe-form="true">
                {title.map(|t| view! { <p class="agents-art__question">{t}</p> })}
                <p class="jds-hint">"Approve this device to reply."</p>
            </div>
        }
        .into_any();
    }
    let state = RwSignal::new(ReplyState::Idle);
    let values: Vec<RwSignal<String>> = fields
        .iter()
        .map(|f| {
            let first = if f.kind == "select" {
                f.options.first().cloned().unwrap_or_default()
            } else {
                String::new()
            };
            RwSignal::new(first)
        })
        .collect();
    let button = submit.clone().unwrap_or_else(|| "Send".to_string());
    let heading = title.clone();
    let rows = fields
        .iter()
        .cloned()
        .zip(values.clone())
        .map(|(field, value)| render_field(field, value, state))
        .collect_view();
    let on_submit = move |ev: ev::SubmitEvent| {
        ev.prevent_default();
        let filled: Vec<String> = values.iter().map(|v| v.get_untracked()).collect();
        let text = form_reply(title.as_deref(), submit.as_deref(), &fields, &filled);
        send_reply(&ctx, id.clone(), text, state);
    };
    view! {
        <form class="jds-form agents-art__reply" data-recipe-form="true" on:submit=on_submit>
            {heading.map(|t| view! { <p class="agents-art__question">{t}</p> })}
            {rows}
            <div class="agents-art__choices">
                <button
                    type="submit"
                    class="jds-btn jds-btn--primary"
                    disabled=move || state.with(ReplyState::locked)
                >
                    {button}
                </button>
            </div>
            {reply_status(state)}
        </form>
    }
    .into_any()
}

fn render_field(field: FormField, value: RwSignal<String>, state: RwSignal<ReplyState>) -> AnyView {
    let label = field.label.clone().unwrap_or_else(|| field.name.clone());
    let locked = move || state.with(ReplyState::locked);
    let control = match field.kind.as_str() {
        "checkbox" => {
            return view! {
                <label class="jds-check">
                    <input
                        type="checkbox"
                        disabled=locked
                        on:change=move |ev| {
                            let on = event_target_checked(&ev);
                            value.set(if on { "yes".into() } else { String::new() });
                        }
                    />
                    <span>{label}</span>
                </label>
            }
            .into_any();
        }
        "textarea" => view! {
            <textarea
                class="jds-textarea"
                rows="3"
                disabled=locked
                on:input=move |ev| value.set(event_target_value(&ev))
            ></textarea>
        }
        .into_any(),
        "select" => view! {
            <select
                class="jds-select"
                disabled=locked
                on:change=move |ev| value.set(event_target_value(&ev))
            >
                {field.options.into_iter().map(|o| view! {
                    <option value=o.clone()>{o.clone()}</option>
                }).collect_view()}
            </select>
        }
        .into_any(),
        _ => view! {
            <input
                type="text"
                class="jds-input"
                disabled=locked
                on:input=move |ev| value.set(event_target_value(&ev))
            />
        }
        .into_any(),
    };
    view! {
        <label class="jds-field">
            <span class="jds-eyebrow jds-eyebrow--muted">{label}</span>
            {control}
        </label>
    }
    .into_any()
}

/// The `task` query parameter of the current address.
fn current_task_query() -> Option<String> {
    #[cfg(target_arch = "wasm32")]
    {
        let search = web_sys::window()?.location().search().ok()?;
        search
            .trim_start_matches('?')
            .split('&')
            .find_map(|pair| pair.strip_prefix("task="))
            .filter(|v| !v.is_empty())
            .map(decode_segment)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        None
    }
}

#[component]
pub fn ArtifactViewer(
    space_id: String,
    artifact_id: String,
    link: RwSignal<Option<AgentLinkInfo>>,
    overview: RwSignal<Option<AgentOverviewInfo>>,
    busy_accept: RwSignal<std::collections::HashSet<String>>,
    on_accept: Callback<String>,
    on_refresh: Callback<()>,
) -> impl IntoView {
    let nav = use_context::<Navigate>();
    let open_chat = use_context::<OpenAgentChat>();
    let space_id = StoredValue::new(space_id);
    let artifact_id = StoredValue::new(artifact_id);
    let task_query = StoredValue::new(current_task_query());
    let is_owner = Memo::new(move |_| link.get().is_some_and(|l| l.linked && l.is_linked_account));
    let can_write = Memo::new(move |_| {
        is_owner.get() && overview.with(|ov| ov.as_ref().is_some_and(|o| is_talk(&o.level)))
    });
    // The live overview's entry for this artifact in this space, and nothing else.
    let listed = Memo::new(move |_| {
        if !is_owner.get() {
            return None;
        }
        overview.with(|ov| {
            let ov = ov.as_ref()?;
            ov.artifacts
                .iter()
                .find(|a| a.id == artifact_id.get_value() && a.space == space_id.get_value())
                .cloned()
        })
    });
    let version = Memo::new(move |_| listed.with(|a| a.as_ref().map(|a| a.version)));
    let space_name = Memo::new(move |_| {
        overview.with(|ov| {
            ov.as_ref()
                .and_then(|ov| ov.spaces.iter().find(|s| s.id == space_id.get_value()))
                .map(|s| s.name.clone())
                .unwrap_or_else(|| space_id.get_value())
        })
    });

    let loaded = RwSignal::new(None::<(u32, Result<ArtifactPage, String>)>);
    Effect::new(move |_| {
        let Some(v) = version.get() else {
            return;
        };
        let url = format!(
            "/api/agents/artifacts/{}/versions/{v}",
            encode_component(&artifact_id.get_value())
        );
        spawn_local(async move {
            let result = api::get_json::<ArtifactPage>(&url).await;
            let _ = loaded.try_set(Some((v, result)));
        });
    });

    // The task in the address is shown only once its own evidence names this artifact.
    let proven_task = RwSignal::new(None::<String>);
    let asked = StoredValue::new(false);
    Effect::new(move |_| {
        if !is_owner.get() || asked.get_value() {
            return;
        }
        let Some(task_ref) = task_query.get_value() else {
            return;
        };
        asked.set_value(true);
        spawn_local(async move {
            if let Ok(evidence) = fetch_evidence(&task_ref).await {
                let matches = evidence
                    .proof
                    .is_some_and(|p| Some(p.id) == artifact_id.try_get_value());
                if matches {
                    let _ = proven_task.try_set(Some(task_ref));
                }
            }
        });
    });
    let task = Memo::new(move |_| {
        let wanted = proven_task.get()?;
        overview.with(|ov| {
            ov.as_ref()?
                .tasks
                .iter()
                .find(|t| t.reference == wanted)
                .cloned()
        })
    });
    let send_back_target = RwSignal::new(None::<AgentTaskInfo>);
    let delete_confirm = RwSignal::new(None::<AgentArtifactInfo>);
    let delete_busy = RwSignal::new(false);
    let delete_uncertain = RwSignal::new(false);
    let delete_error = RwSignal::new(None::<String>);

    let run_delete = move |art: AgentArtifactInfo, confirmed: bool| {
        if delete_busy.get_untracked() || delete_uncertain.get_untracked() {
            return;
        }
        delete_error.set(None);
        delete_busy.set(true);
        let id = art.id.clone();
        let back_space = space_id.get_value();
        spawn_local(async move {
            match delete_artifact(&id, confirmed).await {
                DeleteOutcome::Deleted => {
                    let _ = delete_confirm.try_set(None);
                    let _ = on_refresh.try_run(());
                    if let Some(n) = nav {
                        n.0.run(format!("/agents/space/{}", encode_component(&back_space)));
                    }
                }
                DeleteOutcome::ConfirmFirst => {
                    let _ = delete_confirm.try_set(Some(art));
                }
                DeleteOutcome::Error(err) => {
                    if err.uncertain {
                        let _ = delete_uncertain.try_set(true);
                        let _ = on_refresh.try_run(());
                    }
                    let _ = delete_error.try_set(Some(err.message));
                }
            }
            let _ = delete_busy.try_set(false);
        });
    };

    let go_space = move |ev: ev::MouseEvent| {
        if ev.ctrl_key() || ev.meta_key() || ev.shift_key() {
            return;
        }
        ev.prevent_default();
        if let Some(n) = nav {
            n.0.run(format!(
                "/agents/space/{}",
                encode_component(&space_id.get_value())
            ));
        }
    };
    let new_window = artifact_page_path(
        &space_id.get_value(),
        &artifact_id.get_value(),
        task_query.get_value().as_deref(),
    );

    view! {
        <div data-artifact-view=artifact_id.get_value()>
            <div class="agents-breadcrumb">
                <a
                    href=format!("/agents/space/{}", encode_component(&space_id.get_value()))
                    class="agents-back"
                    on:click=go_space
                >
                    <Icon svg=icons::ARROW_LEFT name="arrow-left" size=15 />
                    {move || space_name.get()}
                </a>
            </div>

            {move || {
                if link.get().is_some() && !is_owner.get() {
                    return view! {
                        <div class="jds-empty jds-empty--page">
                            <div class="jds-empty__title">"Artifact unavailable"</div>
                            <div class="jds-empty__sub">"Only the linked account can view this."</div>
                        </div>
                    }.into_any();
                }
                if overview.with(Option::is_none) {
                    return view! { <p class="jds-load" role="status">"Loading"</p> }.into_any();
                }
                ().into_any()
            }}

            {move || {
                if let Some(art) = listed.get() {
                    let when = format_timestamp(art.at);
                    let href = new_window.clone();
                    let look_only = !can_write.get();
                    return view! {
                        <header class="agents-page__head">
                            <div>
                                <h1 class="agents-page__title">{art.title.clone()}</h1>
                                <div class="agents-page__meta">
                                    {(!art.by.is_empty()).then(|| view! { <span>{art.by.clone()}</span> })}
                                    {when.map(|w| view! { <span>{w}</span> })}
                                    {look_only.then(|| view! {
                                        <span class="jds-badge jds-badge--neutral" data-agent-look-only="true">"Look only"</span>
                                    })}
                                </div>
                            </div>
                            <div class="agents-actions">
                                {look_only.then(|| view! {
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
                                })}
                                <a class="jds-btn jds-btn--quiet" href=href target="_blank" rel="noopener">
                                    "Open in new window"
                                </a>
                                {(!look_only).then(|| {
                                    let art_for_del = art.clone();
                                    view! {
                                        <button
                                            type="button"
                                            class="jds-btn jds-btn--quiet"
                                            data-action="delete-artifact"
                                            disabled=move || delete_busy.get() || delete_uncertain.get()
                                            on:click=move |_| run_delete(art_for_del.clone(), false)
                                        >
                                            "Delete"
                                        </button>
                                    }
                                })}
                            </div>
                        </header>
                    }.into_any();
                }
                if is_owner.get() && overview.with(Option::is_some) {
                    return view! {
                        <div class="jds-empty jds-empty--page">
                            <div class="jds-empty__title">"Artifact not found"</div>
                            <div class="jds-empty__sub">"It may have been removed from herdr."</div>
                        </div>
                    }.into_any();
                }
                ().into_any()
            }}

            {move || (delete_confirm.get().is_none()).then(|| delete_error.get().map(|msg| view! {
                <p class="jds-note jds-note--practical" role="alert">{msg}</p>
            }))}

            <div class="agents-art" class:agents-art--aside=move || task.with(Option::is_some)>
                <div class="agents-art__stack">
                    {move || match loaded.get() {
                        None => version.get().map(|_| view! {
                            <p class="jds-load" role="status">"Loading"</p>
                        }).into_any(),
                        Some((_, Err(msg))) => view! {
                            <p class="jds-note jds-note--practical" role="alert">{msg}</p>
                        }.into_any(),
                        Some((_, Ok(ArtifactPage { blocks: None }))) => view! {
                            <p class="jds-note jds-note--practical">{NO_RECIPE}</p>
                        }.into_any(),
                        Some((v, Ok(ArtifactPage { blocks: Some(blocks) }))) => {
                            let ctx = RecipeCtx {
                                id: artifact_id.get_value(),
                                version: v,
                                can_write: can_write.get(),
                                on_refresh,
                            };
                            render_blocks(blocks, &ctx)
                        }
                    }}
                </div>
                {move || task.get().map(|t| {
                    let (dot_cls, status_label) = task_status_meta(&t.status);
                    let writable = can_write.get();
                    let show_accept = can_accept_task(&t.status, writable);
                    let show_send_back = can_send_back_task(&t.status, writable);
                    let accept_ref = t.reference.clone();
                    let busy_ref = t.reference.clone();
                    let sb_task = t.clone();
                    let chat_ref = t.reference.clone();
                    let chat_key = t.chat.clone();
                    let chat_label = format!("Open {} chat", t.reference);
                    view! {
                        <aside class="agents-art__aside">
                            <section class="agents-art__block">
                                <h2 class="agents-art__block-title">"Task"</h2>
                                <span class="agents-art__question">
                                    {format!("{} {}", t.reference, t.title)}
                                </span>
                                <span class=format!("jds-indicator {dot_cls}")>
                                    <span class="jds-indicator__dot" aria-hidden="true"></span>
                                    {status_label}
                                </span>
                                <div class="agents-art__choices">
                                    {show_accept.then(|| view! {
                                        <button
                                            type="button"
                                            class="jds-btn jds-btn--primary"
                                            data-action="accept-task"
                                            disabled=move || busy_accept.with(|s| s.contains(&busy_ref))
                                            on:click=move |_| on_accept.run(accept_ref.clone())
                                        >
                                            "Accept"
                                        </button>
                                    })}
                                    {show_send_back.then(|| view! {
                                        <button
                                            type="button"
                                            class="jds-btn jds-btn--secondary"
                                            data-action="open-send-back"
                                            on:click=move |_| send_back_target.set(Some(sb_task.clone()))
                                        >
                                            "Send back"
                                        </button>
                                    })}
                                </div>
                            </section>
                            {chat_key.map(|key| view! {
                                <section class="agents-art__block">
                                    <h2 class="agents-art__block-title">"Chat"</h2>
                                    <div class="agents-art__choices">
                                        <button
                                            type="button"
                                            class="jds-btn jds-btn--secondary"
                                            data-action="open-task-chat"
                                            on:click=move |_| {
                                                if let Some(opener) = open_chat {
                                                    opener.0.run(ActiveAgentChat {
                                                        key: key.clone(),
                                                        title: chat_ref.clone(),
                                                        space_name: space_name.get_untracked(),
                                                        is_coordinator: false,
                                                    });
                                                }
                                            }
                                        >
                                            <Icon svg=icons::MESSAGE_SQUARE name="message-square" size=15 />
                                            {chat_label}
                                        </button>
                                    </div>
                                </section>
                            })}
                        </aside>
                    }
                })}
            </div>

            {move || send_back_target.get().map(|task| view! {
                <SendBackDialog
                    task=task
                    on_close=Callback::new(move |_| send_back_target.set(None))
                    on_sent_back=Callback::new(move |_| {
                        send_back_target.set(None);
                        on_refresh.run(());
                    })
                    on_refresh=on_refresh
                />
            })}

            {move || delete_confirm.get().map(|art| {
                let confirmed_art = art.clone();
                view! {
                    <DeleteArtifactDialog
                        artifact=art
                        busy=delete_busy
                        uncertain=Signal::derive(move || delete_uncertain.get())
                        error=delete_error
                        on_confirm=Callback::new(move |_| run_delete(confirmed_art.clone(), true))
                        on_close=Callback::new(move |_| {
                            delete_confirm.set(None);
                            if !delete_uncertain.get_untracked() {
                                delete_error.set(None);
                            }
                        })
                    />
                }
            })}
        </div>
    }
}

#[cfg(test)]
mod tests {
    use leptos::reactive::owner::Owner;
    use leptos::tachys::view::RenderHtml;

    use super::*;

    fn html(recipe: Value) -> String {
        let blocks: Vec<Block> = serde_json::from_value(recipe).unwrap();
        let owner = Owner::new();
        owner.with(|| {
            let ctx = RecipeCtx {
                id: "proof".into(),
                version: 2,
                can_write: true,
                on_refresh: Callback::new(|()| {}),
            };
            render_blocks(blocks, &ctx).to_html()
        })
    }

    #[test]
    fn proof_button_tells_an_unlisted_proof_from_a_missing_one() {
        let at = |body: serde_json::Value| {
            proof_destination("AL-2", serde_json::from_value(body).unwrap())
        };
        assert_eq!(
            at(serde_json::json!({ "proof": { "id": "p", "space": "alpha", "version": 1 } })),
            Ok("/agents/space/alpha/artifacts/p?task=AL-2".to_string())
        );
        assert_eq!(
            at(serde_json::json!({ "proof": { "id": "p", "version": null } })),
            Err("The proof for AL-2 can't be opened yet. Try again in a moment.".to_string())
        );
        assert_eq!(
            at(serde_json::json!({ "proof": { "id": "p", "space": "", "version": 1 } })),
            Err(
                "The proof for AL-2 is outside every open space, so it can't be opened here."
                    .to_string()
            )
        );
        assert_eq!(
            at(serde_json::json!({ "proof": null })),
            Err("AL-2 has no proof.".to_string())
        );
    }

    #[test]
    fn control_1_script_tags_in_a_recipe_are_drawn_as_plain_text() {
        let s = "<script>alert(1)</script>";
        let pic = json!({ "src": "a.png", "caption": s });
        let out = html(json!([
            { "type": "heading", "text": s, "level": 2 },
            { "type": "text", "md": s },
            { "type": "list", "items": [s] },
            { "type": "table", "columns": [{ "label": s }], "rows": [[s]] },
            { "type": "chart", "kind": "bar", "labels": [s], "series": [{ "name": s, "values": [1] }] },
            { "type": "chart", "kind": "pie", "labels": [s], "series": [{ "values": [1] }] },
            { "type": "stats", "items": [{ "label": s, "value": s, "note": s }] },
            { "type": "image", "image": pic },
            { "type": "pair", "before": pic, "after": pic },
            { "type": "code", "text": s, "lang": s },
            { "type": "callout", "tone": "info", "title": s, "md": s },
            { "type": "columns", "columns": [[{ "type": "text", "md": s }]] },
            { "type": "tabs", "tabs": [{ "label": s, "blocks": [{ "type": "text", "md": s }] }] },
            { "type": "details", "summary": s, "blocks": [{ "type": "text", "md": s }] },
            { "type": "choice", "question": s, "options": [{ "label": s, "description": s }] },
            { "type": "form", "title": s, "submit": s,
              "fields": [{ "name": "n", "label": s, "kind": "select", "options": [s] }] },
            { "type": "button", "label": s, "reply": s },
        ]));
        assert!(out.contains("&lt;script&gt;alert(1)"), "{out}");
        assert!(!out.contains("<script"), "{out}");
    }

    #[test]
    fn control_2_a_javascript_link_does_not_open() {
        let md = "[run](javascript:alert(1)) [data](data:text/html,x) [ok](https://example.com)";
        let out = html(json!([
            { "type": "text", "md": md },
            { "type": "callout", "tone": "warn", "md": md },
        ]));
        assert!(out.contains("href=\"https://example.com\""), "{out}");
        assert!(!out.contains("href=\"javascript"), "{out}");
        assert!(!out.contains("href=\"data"), "{out}");
    }

    #[test]
    fn a_picture_only_ever_loads_from_moss() {
        for src in [
            "https://example.com/x.png",
            "../../x.png",
            "//example.com/x.png",
        ] {
            let url = picture_url("proof", 2, src);
            let name = url
                .strip_prefix("/api/agents/artifacts/proof/versions/2/files/")
                .expect("Moss route");
            assert!(!name.contains('/'), "{url}");
        }
    }

    #[test]
    fn an_unknown_block_says_so_and_the_rest_still_draws() {
        let out = html(json!([
            { "type": "hologram" },
            { "type": "text", "md": "still here" },
        ]));
        assert!(out.contains("Can't show this part") || out.contains("Can&#x27;t show this part"));
        assert!(out.contains("still here"));
    }

    #[test]
    fn reply_wording_names_the_question_and_each_field() {
        assert_eq!(choice_reply("Ship it?", "Yes"), "Ship it?: Yes");
        let field = |name: &str, kind: &str| FormField {
            name: name.into(),
            label: None,
            kind: kind.into(),
            options: vec![],
        };
        let fields = [field("note", "text"), field("urgent", "checkbox")];
        assert_eq!(
            form_reply(None, None, &fields, &["  ".into(), String::new()]),
            "Form\nnote: (empty)\nurgent: no"
        );
        assert_eq!(
            form_reply(
                Some("Feedback"),
                None,
                &fields,
                &["ok".into(), "yes".into()]
            ),
            "Feedback\nnote: ok\nurgent: yes"
        );
    }

    #[test]
    fn parses_the_viewer_address() {
        assert_eq!(
            parse_artifact_path("/agents/space/alpha/artifacts/proof-1?task=AL-2"),
            Some(("alpha".into(), "proof-1".into()))
        );
        assert_eq!(parse_artifact_path("/agents/space/alpha"), None);
        assert_eq!(parse_artifact_path("/agents/space/alpha/artifacts/"), None);
        assert_eq!(
            artifact_page_path("alpha", "a b", Some("AL-2")),
            "/agents/space/alpha/artifacts/a%20b?task=AL-2"
        );
    }
}
